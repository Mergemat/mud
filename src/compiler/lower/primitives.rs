//! Stateful audio primitives. Expose coefficient dependencies as ordinary
//! IR values so the existing scheduler can hoist them out of sample loops.
use super::*;

impl Body<'_> {
    pub(super) fn primitive(
        &mut self,
        name: &str,
        args: &[Expr],
        at: &Span,
    ) -> Result<Option<Value>> {
        let (op, signature): (&'static str, &[Type]) = match name {
            "saw" => ("saw", &[Hz]),
            "square" => ("square", &[Hz]),
            "lowpass" => ("lowpass", &[Float, Hz, Float]),
            "highpass" => ("highpass", &[Float, Hz, Float]),
            "bandpass" => ("bandpass", &[Float, Hz, Float]),
            "envelope" => ("envelope", &[Float, Ms, Ms]),
            "compressorGain" => ("compressorGain", &[Float, Db, Float, Ms, Ms]),
            _ => return Ok(None),
        };
        if self.pure || self.spectral {
            return Err(at.error("EFFECT", format!("call {name} inside process")));
        }
        if args.len() != signature.len() {
            return Err(at.error(
                "ARITY",
                format!(
                    "{name} expects {} arguments, got {}",
                    signature.len(),
                    args.len()
                ),
            ));
        }
        let mut values = Vec::new();
        for (arg, ty) in args.iter().zip(signature) {
            let v = self.expr(arg)?;
            expect_type(&arg.span, *ty, v.ty)?;
            values.push(v);
        }
        self.deps.insert(name.to_owned());
        let signal = values[0];
        let mut coefficient =
            |id, value: Value| self.def(Float, value.rate, Op::Math(id, vec![value]));
        let result = match op {
            "saw" | "square" => {
                let index = self.phases;
                self.phases += 1;
                let rate = Rate::Frame.max(signal.rate);
                let phase = self.def(Float, rate, Op::Phase(index, signal));
                self.def(Float, rate, Op::Math(op, vec![phase, signal]))
            }
            "lowpass" | "highpass" | "bandpass" => {
                let g = coefficient("svfG", values[1]);
                let k = coefficient("svfK", values[2]);
                self.def(Float, Rate::Channel, Op::Math(op, vec![signal, g, k]))
            }
            _ => {
                let attack = coefficient("timeCoefficient", values[values.len() - 2]);
                let release = coefficient("timeCoefficient", values[values.len() - 1]);
                let env = self.def(
                    Float,
                    Rate::Channel,
                    Op::Math("envelope", vec![signal, attack, release]),
                );
                if op == "envelope" {
                    env
                } else {
                    self.def(
                        Float,
                        Rate::Channel,
                        Op::Math(op, vec![env, values[1], values[2]]),
                    )
                }
            }
        };
        Ok(Some(result))
    }
}
