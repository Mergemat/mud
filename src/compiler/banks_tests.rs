use super::*;

#[test]
fn banks_expand_like_individual_voices() {
    let source = r#"
        state env[2] = 0;
        buffer lines[2] = 1s;
        fn tap(x: Float) -> Float {
            state z = 0;
            z = z + x;
            return z;
        }
        process {
            let mut mix = 0;
            for i in 0..2 {
                let note = midiKey(i) + i;
                env[i] = tap(midiVelocity(i));
                mix = mix + env[i] * saw(220Hz + note * 1Hz) + read(lines[i], 10ms);
                write(lines[i], input);
            }
            output = mix;
        }
    "#;
    let manual = r#"
        state a = 0;
        state b = 0;
        buffer left = 1s;
        buffer right = 1s;
        fn tap(x: Float) -> Float {
            state z = 0;
            z = z + x;
            return z;
        }
        process {
            let start = 0;
            let noteA = midiKey(0) + 0;
            a = tap(midiVelocity(0));
            let sumA = start + a * saw(220Hz + noteA * 1Hz) + read(left, 10ms);
            write(left, input);
            let noteB = midiKey(1) + 1;
            b = tap(midiVelocity(1));
            let sumB = sumA + b * saw(220Hz + noteB * 1Hz) + read(right, 10ms);
            write(right, input);
            output = sumB;
        }
    "#;
    let a = compile_str(&patch(source)).unwrap();
    let b = compile_str(&patch(manual)).unwrap();
    assert!(a.midi);
    assert_eq!(a.header, b.header);
}

#[test]
fn private_buffers_match_flat_delay_lines_and_reset_independently() {
    let helper = r#"
        buffer shared = 2ms;
        fn cascade(x: Float) -> Float {
            buffer lines[2] = 1ms;
            let mut y = x;
            for i in 0..2 {
                let prev = read(lines[i], 1 / samplerate);
                write(lines[i], y);
                y = prev;
            }
            return y;
        }
        fn nested(x: Float) -> Float { return cascade(x); }
        process {
            let prev = read(shared, 1 / samplerate);
            write(shared, input);
            output = nested(input) + 0.25 * nested(prev);
        }
    "#;
    let flat = r#"
        buffer x = 2ms;
        process {
            output = read(x, 2 / samplerate) + 0.25 * read(x, 3 / samplerate);
            write(x, input);
        }
    "#;
    check_native(
        [("private_lines", patch(helper)), ("flat", patch(flat))],
        r#"
#include <cassert>
int main() {
    private_lines::Kernel a;
    flat::Kernel b;
    for(int rate : {44100, 48000, 96000}) {
        a.prepare(rate);
        b.prepare(rate);
        for(int pass=0;pass<2;++pass) {
            a.reset(); b.reset();
            float l[64]{}, r[64]{}, x[64]{}, y[64]{};
            for(int i=0;i<64;++i) { l[i]=x[i]=(i%7)*0.125f; r[i]=y[i]=0.5f-i/128.f; }
            for(int i=0;i<64;i+=2) a.process(l+i,r+i,2,nullptr);
            b.process(x,y,64,nullptr);
            for(int i=0;i<64;++i) {
                assert(std::abs(l[i]-x[i])<1e-5f);
                assert(std::abs(r[i]-y[i])<1e-5f);
            }
        }
    }
}"#,
    );
}

#[test]
fn private_buffers_enforce_scope_writes_and_expanded_limits() {
    for (body, code) in [
        (
            "fn f()->Float {buffer x=1s;return read(x,1ms);} process{output=f();}",
            "WRITE_COUNT",
        ),
        (
            "fn f()->Float {buffer x=1s;write(x,0);write(x,1);return 1;} process{output=f();}",
            "WRITE_COUNT",
        ),
        (
            "fn f()->Float {buffer x=1s;write(x,1ms);return 1;} process{output=f();}",
            "UNIT_MISMATCH",
        ),
        (
            "fn f()->Float {buffer x=61s;write(x,0);return 1;} process{output=f();}",
            "BUFFER_SIZE",
        ),
        (
            "buffer x=1s; fn f()->Float {return read(x,1ms);} process{output=f();write(x,input);}",
            "EFFECT",
        ),
        (
            "buffer x=1s; fn f()->Float {write(x,1);return 0;} process{output=f();write(x,input);}",
            "EFFECT",
        ),
        (
            "fn f()->Float {buffer x=1s;write(x,0);return 1;} spectral 256 {mask=f();}",
            "SPECTRAL",
        ),
        ("process{buffer x=1s;output=input;}", "BUFFER"),
        (
            "oversample 2; fn f()->Float {buffer x=31s;write(x,0);return 1;} process {output=f()+f();}",
            "BUFFER_LIMIT",
        ),
        (
            "buffer line=60s; fn f()->Float {buffer x=31s;write(x,0);return 1;} process {write(line,0);output=f()+f();}",
            "BUFFER_LIMIT",
        ),
    ] {
        rejects(&patch(body), code);
    }
}

#[test]
fn banks_and_lookahead_are_bounded() {
    for (body, code) in [
        ("state a[0]=0; process{output=0;}", "BANK_SIZE"),
        ("buffer a[4]=60s; process{output=0;}", "BUFFER_LIMIT"),
        ("state a[2]=0; process{output=a[input];}", "BANK_INDEX"),
        ("state a[2]=0; process{output=a[2];}", "UNKNOWN_NAME"),
        (
            "state a[2]=0; process{for i in 0..3 { a[i]=0; } output=a[0];}",
            "ASSIGN_TARGET",
        ),
        (
            "process { for i in 0..1 { let x = 0; } output=x; }",
            "UNKNOWN_NAME",
        ),
        (
            "process { for i in 0..2 { let x = 0; let x = 1; } output=0; }",
            "DUPLICATE",
        ),
        (
            "process { for i in 0..2 { for i in 0..2 {} } output=0; }",
            "DUPLICATE",
        ),
        ("process { for i in 0..0 {} output=0; }", "LOOP_RANGE"),
        ("process { for i in 0..input {} output=0; }", "ORDINAL"),
        (
            "process { for i in 0..2048 { for j in 0..2048 {} } output=0; }",
            "WORK_LIMIT",
        ),
        (
            "process { let mut x = 1Hz; x = 3; output=0; }",
            "UNIT_MISMATCH",
        ),
        ("process { let x = 1; x = 3; output=0; }", "ASSIGN_TARGET"),
        ("process { output = saw(440); }", "UNIT_MISMATCH"),
        (
            "process { output = lowpass(input,440,1); }",
            "UNIT_MISMATCH",
        ),
        (
            "process { output = envelope(input,10ms,2); }",
            "UNIT_MISMATCH",
        ),
        ("latency 0.5; process { output=input; }", "LATENCY_RANGE"),
        ("latency -1; process { output=input; }", "LATENCY_RANGE"),
        (
            "latency 1; latency 2; process { output=input; }",
            "DUPLICATE_LATENCY",
        ),
        (
            "latency 135247; oversample 2; process { output=input; }",
            "LATENCY_RANGE",
        ),
    ] {
        rejects(&patch(body), code);
    }
}

#[test]
fn declared_latency_is_in_host_samples() {
    let spectrum = compile_str(&patch(
        "latency 240; oversample 2; spectral 128 { mask=1; }",
    ))
    .unwrap();
    assert_eq!(spectrum.latency_samples, 240 + 64 + 64);
    assert_eq!(spectrum.timing.at(96000), 240 + 64 + 128);
    let body = "buffer x=1s; process { output=read(x,240/samplerate); write(x,input); }";
    assert_eq!(compile_str(&patch(body)).unwrap().latency_samples, 0);
    check_native(
        [("fixed", patch(&format!("latency 240; {body}")))],
        r#"
#include <cassert>
int main(){
    fixed::Kernel k;
    static_assert(k.latencySamples==240);
    for(int rate : {44100,48000,96000,192000}) {
        k.prepare(rate);
        assert(k.latencyAt(rate)==240);
        float x[512]{1};
        for(int i=0;i<512;i+=32) k.process(x+i,nullptr,32,nullptr);
        for(int i=0;i<512;++i) assert(std::abs(x[i]-(i==240))<0.00003f);
    }
}"#,
    );
}

#[test]
fn native_banks_and_audio_primitives() {
    check_native(
        [
            (
                "mixer",
                patch(
                    r#"
                fn bank(x:Float) -> Float {
                    state z[2]=0;
                    let mut sum=0;
                    for i in 0..2 {
                        z[i]=z[i]+x*(i+1);
                        sum=sum+z[i];
                    }
                    return sum;
                }
                process {
                    let mut result = 0;
                    for i in 0..2 {
                        let x = bank(midiVelocity(i));
                        for j in 0..2 { result=result+x*(j+i); }
                    }
                    output = result;
                }
            "#,
                ),
            ),
            (
                "waves",
                process("output=select(channel==0,saw(9000Hz),square(9000Hz));"),
            ),
            (
                "filter",
                process(
                    "output=select(channel==0,lowpass(input,1000Hz,0.707),highpass(input,1000Hz,0.707));",
                ),
            ),
            ("bp", process("output=bandpass(input,1000Hz,2);")),
            (
                "comp",
                process(
                    "output=select(channel==0, compressorGain(input,-12dB,2,0ms,0ms), envelope(input,10ms,100ms));",
                ),
            ),
            (
                "live",
                patch(
                    "param mode:Choice = Low {Low=1, High=2}; oversample mode; process { output=lowpass(input,100Hz,1)*envelope(input,2ms,30ms); }",
                ),
            ),
        ],
        r#"
#include <cassert>
int main(){
    mixer::Kernel m;
    m.prepare(48000);
    m.setMidi(60,0.5f);
    m.setMidi(61,0.25f);
    float x[4]{};
    m.process(x,nullptr,4,nullptr);
    for(int i=0;i<4;++i) assert(x[i]==3*(0.5f+3*0.25f)*(i+1));
    m.reset();
    m.process(x,nullptr,4,nullptr);
    for(float v:x) assert(v==0);
    constexpr int n=4800;
    float l[n]{},r[n]{};
    waves::Kernel w;
    w.prepare(48000);
    w.process(l,r,n,nullptr);
    auto magnitude=[](const float* p,int hz) {
        double a=0,b=0;
        for(int i=0;i<n;++i){
            double phase=6.28318530718*hz*i/48000;
            a+=p[i]*std::cos(phase); b+=p[i]*std::sin(phase);
        }
        return 2*std::hypot(a,b)/n;
    };
    // The third harmonic would fold from 27 kHz to 21 kHz.
    assert(magnitude(l,9000)>.5 && magnitude(r,9000)>1);
    assert(magnitude(l,21000)<.08 && magnitude(r,21000)<.15);
    filter::Kernel f;
    f.prepare(48000);
    std::fill_n(l,n,1); std::fill_n(r,n,1);
    f.process(l,r,n,nullptr);
    assert(std::abs(l[n-1]-1)<1.e-5 && std::abs(r[n-1])<1.e-5);
    f.reset();
    std::fill_n(l,n,0); std::fill_n(r,n,0);
    f.process(l,r,n,nullptr);
    assert(!l[0] && !r[0]);
    bp::Kernel b;
    b.prepare(48000);
    for(int i=0;i<n;++i) l[i]=std::sin(6.28318530718*i/48);
    b.process(l,nullptr,n,nullptr);
    assert(std::abs(magnitude(l,1000)-1)<.01);
    comp::Kernel c;
    c.prepare(48000);
    std::fill_n(l,n,1); std::fill_n(r,n,1);
    c.process(l,r,n,nullptr);
    assert(std::abs(l[0]-std::pow(10.,-.3))<1.e-6);
    assert(std::abs(r[479]-(1-std::exp(-1.)))<1.e-5);
    live::Kernel d;
    d.prepare(48000);
    for(float mode:{1.f,2.f,1.f}) {
        std::fill_n(l,n,1);
        d.process(l,nullptr,n,&mode);
        assert(d.faults==0 && std::abs(l[n-1]-1)<.001);
    }
}"#,
    );
}

#[test]
fn record_fields_are_independent_and_typed() {
    let code = r#"
        state voices[4] = { pitch: 110Hz, level: 0, gate: false };
        process {
            let mut mix = 0;
            for v in 0..4 {
                voices[v].gate = midiVelocity(v) > 0;
                voices[v].level = lerp(voices[v].level, select(voices[v].gate, 1, 0), .01);
                voices[v].pitch = 440Hz * exp2((midiKey(v)-69)/12);
                mix = mix + saw(voices[v].pitch)*voices[v].level;
            }
            output = mix * .2;
        }
    "#;
    let compiled = compile_str(&patch(code)).unwrap();
    assert!(compiled.header.contains("MUD_VOICE_COUNT 4"));
    rejects(&patch(&code.replace("440Hz", "440")), "UNIT_MISMATCH");
    rejects(&patch(&code.replace("level: 0", "pitch: 0")), "DUPLICATE");
    rejects(
        &patch("state a[2]=0; state a=0; process { output=a; }"),
        "DUPLICATE",
    );
    rejects(
        &patch("state a=0;process{for a in 0..2 {a=3;} output=a;}"),
        "LOOP_INDEX",
    );
}

#[test]
fn partitioned_convolution_matches_direct_stereo_and_reset() {
    let dir = tempfile::tempdir().unwrap();
    let impulse = dir.path().join("room.wav");
    let mut wav = hound::WavWriter::create(
        &impulse,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for n in 0..18024 {
        for c in 0..2 {
            let gain = if n == 0 {
                0.5
            } else {
                (((n * 31 + c * 17 + 13) % 47) - 23) as f32 / 4096.
            };
            wav.write_sample::<f32>(gain).unwrap();
        }
    }
    wav.finalize().unwrap();
    let entry = dir.path().join("Room.mud");
    let code = patch(r#"impulse room "room.wav"; process {output=input |> room;}"#);
    fs::write(&entry, &code).unwrap();
    let program = compile(&entry).unwrap();
    assert_eq!(program.latency_samples, 0);
    assert_eq!(program.impulses, vec![impulse.canonicalize().unwrap()]);
    fs::write(&entry, code.replace("process", "oversample 2; process")).unwrap();
    assert_eq!(compile(&entry).unwrap_err().code, "IMPULSE");
    fs::write(&entry, code.replace("input |>", "input*1Hz |>")).unwrap();
    assert_eq!(compile(&entry).unwrap_err().code, "UNIT_MISMATCH");
    fs::write(
        &entry,
        code.replace(
            "output=input |> room;",
            "for i in 0..6 {let a=room(input);} output=input;",
        ),
    )
    .unwrap();
    assert_eq!(compile(&entry).unwrap_err().code, "IMPULSE");
    check_headers(
        [("conv", program.header)],
        r#"
#include <cassert>
#include <cstdlib>
#include <new>
static bool rt = false;
void* operator new(std::size_t n) { assert(!rt); if(auto p=std::malloc(n)) return p; throw std::bad_alloc(); }
void operator delete(void* p) noexcept { std::free(p); }
void operator delete(void* p,std::size_t) noexcept { std::free(p); }
float h(int j, int c) {return j==0 ? .5f : float((j*31+c*17+13)%47-23)/4096.f;}
int main(){
    conv::Kernel k;
    constexpr int size=24000;
    std::vector<float> l(size),r(size);
    k.prepare(48000);
    rt=true;
    for(int chunk : {1, 31, 256, 511}) {
        k.reset();
        std::fill_n(l.data(),size,0);
        std::fill_n(r.data(),size,0);
        for(int i=0;i<1024;++i) l[i]=r[i]=float(i*11%29-14)/64.f;
        for(int i=0;i<size;i+=chunk) k.process(l.data()+i,r.data()+i,std::min(chunk,size-i),nullptr);
        for(int i=0;i<size;++i) {
            for(int c=0;c<2;++c) {
                double expected=0;
                for(int j=std::max(0,i-18023);j<=std::min(i,1023);++j)
                    expected += h(i-j,c)*float(j*11%29-14)/64.f;
                assert(std::abs((c?r:l)[i]-expected)<2e-6);
            }
        }
        assert(k.faults==0);
    }
    rt=false;
    // Reprepare at a different rate, then reset halfway through a tail.
    k.prepare(96000);
    rt=true;
    k.reset();
    std::fill_n(l.data(),size,0);
    l[0]=1;
    k.process(l.data(),nullptr,1039,nullptr);
    assert(l[0]>0 && l[100]!=0);
    k.reset();
    std::fill_n(l.data(),size,0);
    k.process(l.data(),nullptr,size,nullptr);
    for(float x:l) assert(x==0);
    rt=false;
}"#,
    );
}

#[test]
fn auxiliary_buses_and_stems_are_sample_aligned() {
    let source = patch(
        "process { stem dry=input; stem key=sidechain(2); output=otherSidechain(2)+sidechain+input; }",
    );
    let c = compile_str(&source).unwrap();
    assert_eq!(c.stems, ["dry", "key"]);
    assert_eq!(c.sidechains, 2);
    for body in [
        "process {output=sidechain(0);}",
        "process {output=otherSidechain(5);}",
        "process {output=sidechain(1.5);}",
        "oversample 2; process {output=sidechain(2);}",
        "oversample 2; process {stem fx=input;output=fx;}",
        "process {stem freq=1Hz;output=0;}",
        "spectral fs 128 {mask=1;} process {stem dry=input;output=input |> fs;}",
        "spectral fs 128 {mask=1;} process {stem wet=input |> fs;output=input;}",
    ] {
        assert!(compile_str(&patch(body)).is_err(), "{body}");
    }
    let aligned = patch("spectral fs 128 {mask=1;} process {stem wet=input |> fs;output=wet;}");
    check_native(
        [("routing", source), ("aligned", aligned)],
        r#"
#include <cassert>
int main() {
    aligned::Kernel x;
    x.prepare(48000);
    float dirac[512]{1}, wet[512]{};
    x.stems[0][0]=wet;
    x.process(dirac,nullptr,512,nullptr);
    for (int i=0;i<512;++i) assert(wet[i]==dirac[i] && std::abs(wet[i]-(i==aligned::Kernel::latencySamples))<0.0001f);
    routing::Kernel k;
    k.prepare(48000);
    float l[3]{1,2,3}, r[3]{4,5,6}, key[3]{7,8,9}, a[3]{10,11,12}, b[3]{13,14,15};
    float y[3]{}, z[3]{};
    k.setSidechain(key,nullptr);
    k.setSidechain(a,b,1);
    k.stems[0][0] = a; k.stems[0][1] = b;
    k.stems[1][0] = y; k.stems[1][1] = z;
    k.process(l,r,3,nullptr);
    for (int i=0;i<3;++i) {
        assert(l[i]==21+3*i && r[i]==21+3*i);
        assert(a[i]==1+i && b[i]==4+i);
        assert(y[i]==10+i && z[i]==13+i);
    }
    k.reset();
    k.process(l,nullptr,3,nullptr);
    assert(l[0]==21 && a[0]==1);
}
"#,
    );
}

#[test]
fn independent_surround_channels_exclude_pair_specific_programs() {
    for body in [
        "process { output=other; }",
        "process { output=input*(1-channel); }",
        "process { output=input*sidechain; }",
        "process { stem sub=input; output=sub; }",
        "process { output=midiVelocity(0); }",
        "spectral 128 { mask=otherMagnitude; }",
        "spectral fx 128 { mask=channel; } process { output=input |> fx; }",
    ] {
        assert!(
            !compile_str(&patch(body)).unwrap().independent_channels,
            "{body}"
        );
    }
    for body in [
        "state prev=0; process {output=prev; prev=input;}",
        "spectral fx 128 { mask=1; } process { output=input |> fx; }",
        "oversample 2; process { output=input; }",
    ] {
        assert!(
            compile_str(&patch(body)).unwrap().independent_channels,
            "{body}"
        );
    }
}

#[test]
fn idle_notes_skip_reads_but_preserve_timing_and_release() {
    check_native(
        [
            (
                "played",
                patch(
                    r#"
                state amp[2]=0;
                process {
                    let mut sum=0;
                    for i in 0..2 {
                        let pos=phasor(1Hz)*2000ms;
                        let x=sampleAt(pos);
                        amp[i]=max(midiVelocity(i),amp[i]-.25);
                        let level=amp[i];
                        sum=sum+level*x;
                    }
                    output=sum;
                }
            "#,
                ),
            ),
            (
                "reference",
                patch("process { output=sampleAt(phasor(1Hz)*2000ms); }"),
            ),
            (
                "shared",
                patch("process { let x=sampleAt(1ms,1); output=select(midiVelocity(0)>0,x,0)+x; }"),
            ),
            (
                "choice",
                patch(
                    "process { output=select(midiVelocity(0)>0,sampleAt(1ms,1),sampleAt(2ms,-1)); }",
                ),
            ),
        ],
        r#"
#include <cassert>
static float pcm[2048]{};
static int reads=0;
template<class K> void setup(K& k) {
    k.prepare(48000);
    k.setStream({&reads,[](void*,int,int,int& start,int& length) noexcept {
        ++reads; start=0; length=2048; return (const float*)pcm;
    },[](void*) noexcept {}},2048,48000);
}
int main(){
    for(int i=0;i<2048;++i) pcm[i]=.5f+.4f*std::cos(i*2.2);
    played::Kernel k;
    reference::Kernel ref;
    setup(k); setup(ref);
    float a[128]{},b[128]{};
    ref.process(b,nullptr,128,nullptr);
    reads=0;
    k.process(a,nullptr,64,nullptr);
    assert(!reads);
    k.setMidi(60,1);
    k.process(a+64,nullptr,32,nullptr);
    assert(reads==32);
    k.setMidi(60,0);
    k.process(a+96,nullptr,32,nullptr);
    assert(reads==35);
    for(int i=0;i<128;++i){
        const float gain=i<64?0.f:i<96?1.f:std::max(0.f,1.f-.25f*(i-95));
        assert(std::abs(a[i]-gain*b[i])<.000001f);
    }
    shared::Kernel s;
    choice::Kernel c;
    setup(s); setup(c);
    reads=0;
    s.process(a,nullptr,1,nullptr);
    assert(reads==1 && a[0]==pcm[48]);
    c.process(a,nullptr,1,nullptr);
    assert(reads==2 && a[0]==pcm[96]);
    c.setMidi(60,1);
    c.process(a,nullptr,1,nullptr);
    assert(reads==3 && a[0]==pcm[48]);
}
"#,
    );
}
