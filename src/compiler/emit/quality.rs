//! Generate a single DSP body and only instantiate the resampling rates
//! declared by this plugin. Both sides of a transition use the same body.
use super::*;
use crate::compiler::Param;

pub(super) fn snapped(param: &Param, target: String) -> String {
    if param.mapping.step > 0. {
        let (lo, hi, step) = (param.min, param.max, param.mapping.step);
        return format!(
            "[](float x) {{ return std::clamp({lo:e}f + std::round((x - {lo:e}f) / {step:e}f) * {step:e}f, {lo:e}f, {hi:e}f); }}({target})"
        );
    }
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
    out.push_str("    int detectorWarmup() const noexcept {\n        int window = 0;\n");
    if p.bells() {
        out.push_str("        window = sp.hostSize;\n");
    }
    for (i, &id) in p.stage_calls.iter().enumerate() {
        if p.stages[id].kernel.bells() {
            writeln!(out, "        window = std::max(window, fx{i}.window());").unwrap();
        }
    }
    out.push_str("        return window + window/2;\n    }\n");
    out.push_str("    struct Quality {\n");
    for i in p.settings.keys() {
        writeln!(out, "        int q{i};").unwrap();
    }
    out.push_str("        bool operator!=(const Quality& rhs) const noexcept {return false");
    for i in p.settings.keys() {
        write!(out, " || q{i} != rhs.q{i}").unwrap();
    }
    out.push_str(";}\n    } mode {};\n");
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
    if p.spectrum.is_some() {
        out.push_str("        sp.inherit(previous.sp);\n");
    }
    for i in 0..p.stage_calls.len() {
        writeln!(out, "        fx{i}.inherit(previous.fx{i});").unwrap();
    }
    for i in 0..if p.spectrum.is_some() {
        0
    } else {
        p.states.len()
    } {
        writeln!(
            out,
            "        std::memcpy(s{i}, previous.s{i}, sizeof(s{i}));"
        )
        .unwrap();
    }
    for (_, id) in primitives::sites(p) {
        writeln!(
            out,
            "        std::memcpy(hist{id}, previous.hist{id}, sizeof(hist{id}));"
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
    if p.factors() == [1] {
        out.push_str("        }\n    }\n    void prime(int, const float*, unsigned) noexcept {}\n");
        return;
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

pub(super) fn wrapper(out: &mut String, p: &Program) {
    writeln!(
        out,
        r#"
struct Kernel final {{
#ifdef MUD_SAMPLE_INPUT
    using SampleStream = Voice::SampleStream;
#endif
    using Quality = Voice::Quality;
    static constexpr int latencySamples = Voice::latencySamples;
    static constexpr int latencyAt(double hz) noexcept {{ return Voice::latencyAt(hz); }}
    static constexpr int firDelay = {};
    static constexpr int tapCount = {};
    Quality requested(const float* params) noexcept {{
        Quality target {{}};"#,
        p.fir_delay(),
        p.observations.len()
    )
    .unwrap();
    for i in p.settings.keys() {
        let param = &p.params[*i];
        let value = snapped(param, format!("params[{i}]"));
        writeln!(
            out,
            r#"        if (params && std::isfinite(params[{i}])) target.q{i} = int({value});
        else {{ if (params) ++faults; target.q{i} = {}; }}"#,
            param.default as usize
        )
        .unwrap();
    }
    out.push_str("        return target;\n    }\n");
    if p.settings.values().any(Option::is_some) {
        out.push_str("#define MUD_OFFLINE_QUALITY 1\n    static void applyOffline(float* values) noexcept {\n");
        // Snapshot every source before writing any target, so shared menus
        // and parameters used in another role remain order independent.
        for (&i, setting) in &p.settings {
            if let Some(Bounce::Param(source)) = setting {
                writeln!(out, "        const float bounce{i} = values[{source}];").unwrap();
            }
        }
        for (&i, setting) in &p.settings {
            match setting {
                Some(Bounce::Fixed(n)) => writeln!(out, "        values[{i}] = {n}.f;").unwrap(),
                Some(Bounce::Param(_)) => {
                    writeln!(out, "        values[{i}] = bounce{i};").unwrap()
                }
                None => (),
            }
        }
        out.push_str("    }\n");
    }
    if !p.published.is_empty() {
        out.push_str("    float observation(int i) const noexcept { return active >= 0 ? paths[active].dsp.observation(i) : 0.0f; }\n");
    }
    out.push_str(include_str!("../quality.inc"));
}
