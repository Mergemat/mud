//! Generate a single DSP body and only instantiate the resampling rates
//! declared by this plugin. Both sides of a transition use the same body.
use super::*;
use crate::compiler::Param;

pub(super) fn snapped(param: &Param, target: String) -> String {
    if param.choices.is_empty() {
        return target;
    }
    let mut result = format!("{:e}f", param.max);
    for pair in param.choices.windows(2).rev() {
        let a = pair[0].value;
        let middle = (f64::from(a) + f64::from(pair[1].value)) * 0.5;
        result = format!("(double(v) < {middle:e} ? {a:e}f : {result})");
    }
    format!("[](float v) {{ return {result}; }}({target})")
}

pub(super) fn voice(out: &mut String, p: &Program) {
    out.push_str(
        r#"
    int factor = 1;
    void resume(const Voice& previous) noexcept {
        // The resampling histories are rate-specific. Preserve the DSP's
        // channel state, phase in cycles and remaining ramp time instead.
        (void)previous;
"#,
    );
    if p.hidden > 0 {
        out.push_str("        std::memcpy(hidden, previous.hidden, sizeof(hidden));\n");
    }
    for i in 0..p.states.len() {
        writeln!(
            out,
            "        std::memcpy(s{i}, previous.s{i}, sizeof(s{i}));"
        )
        .unwrap();
    }
    for i in 0..p.phases {
        writeln!(out, "        for (int c = 0; c < 2; ++c) ph{i}[c] = previous.ph{i}[c] * factor / previous.factor;").unwrap();
    }
    for (i, param) in p.params.iter().enumerate() {
        if param.smooth_ms > 0.0 {
            writeln!(
                out,
                r#"        {{
            const auto& old = previous.ramp{i};
            auto& next = ramp{i};
            next.initialized = old.initialized;
            next.current = old.current;
            next.start = old.start;
            next.goal = old.goal;
            next.remaining = int(double(old.remaining) * next.length / old.length + 0.5);
            if (!next.remaining) next.current = next.goal;
        }}"#
            )
            .unwrap();
        }
    }
    out.push_str(r#"    }

    template<bool Stereo, bool Trace>
    void dispatch(float* l, float* r, int n, const float* values, float* a, float* b, int tap) noexcept {
        switch (factor) {
"#);
    for f in p.factors() {
        let op = if f == 1 {
            "render<Stereo, Trace>".to_string()
        } else {
            format!("oversampled<Stereo, Trace, {f}>")
        };
        writeln!(
            out,
            "            case {f}: return {op}(l, r, n, values, a, b, tap);"
        )
        .unwrap();
    }
    out.push_str(
        r#"        }
    }

    void prime(int c, const float* ring, unsigned end) noexcept {
        // At most one FIR length, independent of host block size.
        if (factor == 1) return;
        float scratch[osFactor];
        for (unsigned i = end - 80; i != end; ++i) {
            const auto x = clean(ring[i & 127]);
            switch (factor) {
"#,
    );
    for f in p.factors().into_iter().filter(|&f| f > 1) {
        writeln!(
            out,
            "                case {f}: interpolate<{f}>(resampler[c], x, scratch); break;"
        )
        .unwrap();
    }
    out.push_str("            }\n        }\n    }\n");
}

pub(super) fn wrapper(out: &mut String, p: &Program, i: usize) {
    let param = &p.params[i];
    let target = snapped(param, "raw".into());
    writeln!(
        out,
        r#"
struct Kernel final {{
    static constexpr int latencySamples = Voice::latencySamples;
    static constexpr int defaultFactor = {};
    static constexpr int selector = {i};
    static constexpr int tapCount = {};
    static int requested(const float* params) noexcept {{
        if (!params || !std::isfinite(params[selector])) return defaultFactor;
        const auto raw = params[selector];
        return int({target});
    }}"#,
        p.oversample,
        p.observations.len()
    )
    .unwrap();
    if !p.published.is_empty() {
        out.push_str("    float observation(int i) const noexcept { return active >= 0 ? paths[active].dsp.observation(i) : 0.0f; }\n");
    }
    out.push_str(include_str!("../quality.inc"));
}
