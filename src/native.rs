//! A narrowly scoped ABI around the very same header used by the plugin.
//! The immutable library lives for the entire lifetime of every kernel.
use crate::compiler::Compiled;
use anyhow::{Context, Result, bail, ensure};
use libloading::Library;
use std::{
    env,
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
    process::Command,
    ptr::{self, NonNull},
    sync::OnceLock,
    time::Instant,
};

const SHIM: &str = r#"
#include "kernel.hpp"
#include <cstdint>
#include <memory>
template<class T> auto midi(T* k,int i,float v,int) -> decltype(k->setMidi(i,v)) {k->setMidi(i,v);}
template<class T> void midi(T*,int,float,...) {}
template<class T> auto side(T* k,const float* l,const float* r,int) -> decltype(k->setSidechain(l,r)) {k->setSidechain(l,r);}
template<class T> void side(T*,const float*,const float*,...) {}
template<class T> auto sample(T* k,const float* l,const float* r,int n,double hz,int) -> decltype(k->setSample(l,r,n,hz),true) {k->setSample(l,r,n,hz);return true;}
template<class T> bool sample(T*,const float*,const float*,int,double,...) {return false;}
#ifdef _WIN32
#define MUD_API __declspec(dllexport)
#else
#define MUD_API
#endif
extern "C" {
MUD_API bool w_sample(mud::Kernel* k,const float* l,const float* r,int n,double hz) noexcept {return sample(k,l,r,n,hz,0);}
MUD_API void w_midi(mud::Kernel* k, int i, float v) noexcept { midi(k,i,v,0); }
MUD_API mud::Kernel* w_create(double rate) noexcept {
    try {
        auto k = std::make_unique<mud::Kernel>();
        k->prepare(rate);
#ifdef MUD_HAS_MIDI_OUTPUT
        k->events=new mud::Kernel::MidiOutput{};
#endif
        return k.release();
    } catch (...) { return nullptr; }
}
MUD_API void w_destroy(mud::Kernel* k) noexcept {
#ifdef MUD_HAS_MIDI_OUTPUT
    delete k->events;
#endif
    delete k;
}
MUD_API void w_reset(mud::Kernel* k) noexcept {
#ifdef MUD_HAS_MIDI_OUTPUT
    *k->events={};
#endif
    k->reset();
}
MUD_API int w_read_midi(mud::Kernel* k, uint64_t* dst, int capacity) noexcept {
#ifdef MUD_HAS_MIDI_OUTPUT
    const auto& bus=*k->events;
    if (bus.dropped || bus.count>capacity) return -1;
    for (int i=0;i<bus.count;++i) {
        const auto& ev=bus.events[i];
        dst[i]=(uint64_t(ev.frame)<<24)|(ev.data[0]<<16)|(ev.data[1]<<8)|ev.data[2];
    }
    return bus.count;
#else
    return 0;
#endif
}
MUD_API void w_tempo(mud::Kernel* k, double bpm) noexcept { k->setTempo(bpm, bpm > 0.0); }
MUD_API void w_position(mud::Kernel* k,int field,double a,double b) noexcept {
    auto t=k->position();
    switch (field) {
        case 0: t.ppq=a; break;
        case 1: t.playing=(a!=0); break;
        case 2: t.top=int(a); t.bottom=int(b); break;
        case 3: t.start=a; t.end=b; t.looping=b>a; break;
        case 4: t.bar=a; break;
    }
    k->setTransport(t);
}
MUD_API uint64_t w_faults(mud::Kernel* k) noexcept { return k->faults; }
MUD_API int w_observations(mud::Kernel* k, float* out, int count) noexcept {
#ifdef MUD_OBSERVATIONS
    if (out) for (int i = 0; i < std::min(count, MUD_OBSERVATIONS); ++i)
        out[i] = k->observation(i);
    return MUD_OBSERVATIONS;
#else
    return 0;
#endif
}
MUD_API void w_process(mud::Kernel* k, float* l, float* r, int n, const float* p, float* a, float* b, int i, const float* const* keys) noexcept {
#ifdef MUD_HAS_MIDI_OUTPUT
    k->events->begin();
#endif
#ifdef MUD_MULTI_AUX
    for (int bus=0;bus<MUD_MULTI_AUX;++bus) k->setSidechain(keys[2*bus],keys[2*bus+1],bus);
    k->process(l,r,n,p,a,b,i);
    for (int bus=0;bus<MUD_MULTI_AUX;++bus) k->setSidechain(nullptr,nullptr,bus);
#else
    side(k,keys[0],keys[1],0);
    k->process(l,r,n,p,a,b,i);
    side(k,nullptr,nullptr,0);
#endif
}
}
"#;
// Universal Mac builds target baseline x86_64 without fused multiply-add.
// Match its rounding when the reference is compiled on an ARM machine.
fn clang_flags(slice: Option<&str>) -> [&'static str; 6] {
    [
        "-std=c++17",
        "-O3",
        "-DNDEBUG",
        "-fno-math-errno",
        "-fno-trapping-math",
        if slice == Some("x86_64") {
            "-ffp-contract=off"
        } else {
            "-ffp-contract=on"
        },
    ]
}

#[test]
fn intel_reference_has_a_distinct_kernel_cache_key() {
    assert_eq!(clang_flags(None), clang_flags(Some("arm64")));
    assert_ne!(
        clang_flags(None).join(" "),
        clang_flags(Some("x86_64")).join(" ")
    );
    assert!(clang_flags(Some("x86_64")).contains(&"-ffp-contract=off"));
}

type Raw = *mut c_void;
type Render = unsafe extern "C" fn(
    Raw,
    *mut f32,
    *mut f32,
    i32,
    *const f32,
    *mut f32,
    *mut f32,
    i32,
    *const *const f32,
);

pub struct Engine {
    _library: Library,
    create: unsafe extern "C" fn(f64) -> Raw,
    destroy: unsafe extern "C" fn(Raw),
    reset: unsafe extern "C" fn(Raw),
    sample: unsafe extern "C" fn(Raw, *const f32, *const f32, i32, f64) -> bool,
    midi: unsafe extern "C" fn(Raw, i32, f32),
    read_midi: unsafe extern "C" fn(Raw, *mut u64, i32) -> i32,
    position: unsafe extern "C" fn(Raw, i32, f64, f64),
    tempo: unsafe extern "C" fn(Raw, f64),
    faults: unsafe extern "C" fn(Raw) -> u64,
    observations: unsafe extern "C" fn(Raw, *mut f32, i32) -> i32,
    process: Render,
    parameters: usize,
    taps: usize,
    timing: crate::compiler::Timing,
    pub cached: bool,
    pub load_ms: f64,
    pub hash: String,
}

pub struct Instance<'a> {
    raw: NonNull<c_void>,
    engine: &'a Engine,
    rate: u32,
    clean: bool,
    pub midi_output: Option<Vec<[usize; 4]>>,
    sample: Option<crate::audio::Audio>,
}

pub fn cache_dir() -> Result<PathBuf> {
    if let Some(d) = env::var_os("MUD_CACHE") {
        return Ok(d.into());
    }
    let home = env::home_dir().context("Set MUD_CACHE or configure a home directory")?;
    Ok(Path::new(&home).join(if cfg!(target_os = "macos") {
        "Library/Caches/mud-lang"
    } else {
        ".cache/mud-lang"
    }))
}

fn compiler() -> Result<Command> {
    if let Some(tool) = env::var_os("MUD_CXX") {
        return Ok(Command::new(tool));
    }
    #[cfg(windows)]
    {
        find_msvc_tools::find(env::consts::ARCH, "cl.exe")
            .context("Install Visual Studio C++ build tools and the Windows SDK or set MUD_CXX")
    }
    #[cfg(not(windows))]
    Ok(Command::new("clang++"))
}

fn msvc(cmd: &Command) -> bool {
    cfg!(windows)
        && Path::new(cmd.get_program())
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case("cl") || s.eq_ignore_ascii_case("clang-cl"))
}

pub fn ready() -> bool {
    compiler().is_ok_and(|mut cmd| {
        let flag = if msvc(&cmd) { "/?" } else { "--version" };
        cmd.arg(flag).output().is_ok_and(|o| o.status.success())
    })
}

fn toolchain(cmd: &Command) -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        // Avoid a subprocess on cache hits. Fingerprint the selected compiler and SDK.
        let tool = cmd.get_program();
        let path = env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(tool))
            .find(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from(tool));
        let stamp = |p: &Path| fs::metadata(p).ok().and_then(|m| m.modified().ok());
        format!(
            "{} {} {tool:?} {:?} {:?} {:?} {:?} {:?}",
            env::consts::OS,
            env::consts::ARCH,
            path,
            stamp(&path),
            env::var_os("SDKROOT"),
            env::var_os("DEVELOPER_DIR"),
            stamp(Path::new(
                "/Library/Developer/CommandLineTools/usr/bin/clang"
            ))
        )
    })
}

impl Engine {
    pub fn load(program: &Compiled) -> Result<Self> {
        Self::load_for_slice(program, None)
    }

    pub fn load_for_slice(program: &Compiled, slice: Option<&str>) -> Result<Self> {
        let start = Instant::now();
        let mut key = blake3::Hasher::new();
        let kernel = crate::project::kernel(program)?;
        let mut cmd = compiler()?;
        let flags: &[&str] = if msvc(&cmd) {
            &[
                "/nologo",
                "/std:c++17",
                "/utf-8",
                "/EHsc",
                "/O2",
                "/MD",
                "/DNDEBUG",
                "/bigobj",
                "/LD",
            ]
        } else {
            &clang_flags(slice)
        };
        for v in [toolchain(&cmd), &flags.join(" "), SHIM, &kernel] {
            key.update(v.as_bytes()).update(&[0]);
        }
        let hash = key.finalize().to_hex().to_string();
        let root = cache_dir()?.join("kernels");
        fs::create_dir_all(&root)?;
        let target = root.join(format!("{hash}.{}", env::consts::DLL_EXTENSION));
        let cached = target.is_file();
        if !cached {
            // Build in a private directory, then atomically publish the complete file.
            // Concurrent processes can compile the same source without loading half a dylib.
            let tmp = tempfile::Builder::new()
                .prefix("native-")
                .tempdir_in(&root)?;
            fs::write(tmp.path().join("kernel.hpp"), kernel.as_bytes())?;
            fs::write(tmp.path().join("native.cpp"), SHIM)?;
            let lib = tmp
                .path()
                .join(format!("native.{}", env::consts::DLL_EXTENSION));
            cmd.current_dir(tmp.path()).args(flags);
            if msvc(&cmd) {
                cmd.args(["native.cpp", "/Fe:native.dll"]);
            } else {
                if cfg!(target_os = "macos") {
                    cmd.arg("-dynamiclib");
                } else {
                    cmd.arg("-shared");
                    if !cfg!(windows) {
                        cmd.arg("-fPIC");
                    }
                }
                cmd.arg("native.cpp").arg("-o").arg(&lib);
            }
            let out = cmd
                .output()
                .context("Cannot run the native C++ compiler. Check MUD_CXX")?;
            if !out.status.success() {
                bail!(
                    "kernel compilation failed\n{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            fs::rename(lib, &target)?;
        }
        // SAFETY: The only loaded code comes from the generated header plus SHIM.
        // The private user cache and host compiler are trusted to the same degree as this executable.
        unsafe {
            let lib =
                Library::new(&target).with_context(|| format!("loading {}", target.display()))?;
            Ok(Self {
                create: *lib.get(b"w_create\0")?,
                destroy: *lib.get(b"w_destroy\0")?,
                observations: *lib.get(b"w_observations\0")?,
                process: *lib.get(b"w_process\0")?,
                reset: *lib.get(b"w_reset\0")?,
                faults: *lib.get(b"w_faults\0")?,
                sample: *lib.get(b"w_sample\0")?,
                midi: *lib.get(b"w_midi\0")?,
                read_midi: *lib.get(b"w_read_midi\0")?,
                position: *lib.get(b"w_position\0")?,
                tempo: *lib.get(b"w_tempo\0")?,
                _library: lib,
                parameters: program.params.len(),
                taps: program.observations.len(),
                timing: program.timing,
                cached,
                hash: blake3::hash(kernel.as_bytes()).to_hex().to_string(),
                load_ms: start.elapsed().as_secs_f64() * 1000.,
            })
        }
    }
    pub fn prepare(&self, rate: u32) -> Result<Instance<'_>> {
        ensure!(
            (8000..=192000).contains(&rate),
            "sample rate must be 8000..192000"
        );
        // SAFETY: every creation has exactly one destroy, bound to the library by 'a.
        let raw = NonNull::new(unsafe { (self.create)(rate as f64) })
            .context("kernel preparation failed")?;
        Ok(Instance {
            engine: self,
            raw,
            rate,
            clean: true,
            midi_output: None,
            sample: None,
        })
    }
}
impl Drop for Instance<'_> {
    fn drop(&mut self) {
        unsafe { (self.engine.destroy)(self.raw.as_ptr()) }
    }
}
impl Instance<'_> {
    pub fn set_sample(&mut self, a: crate::audio::Audio) -> Result<()> {
        ensure!(
            a.left.len() == a.right.len() && !a.left.is_empty(),
            "expected equal, nonempty sample channels"
        );
        let frames = i32::try_from(a.left.len())?;
        // SAFETY: the two vectors stay owned by this instance through kernel destruction.
        ensure!(
            unsafe {
                (self.engine.sample)(
                    self.raw.as_ptr(),
                    a.left.as_ptr(),
                    a.right.as_ptr(),
                    frames,
                    a.rate.into(),
                )
            },
            "processor does not use sampleAt or sampleDuration"
        );
        self.sample = Some(a);
        Ok(())
    }
    pub fn latency_samples(&self) -> usize {
        self.engine.timing.at(self.rate)
    }
    pub fn start(&mut self, rate: u32, bpm: Option<f64>) -> Result<()> {
        ensure!(rate == self.rate, "kernel and audio sample rates differ");
        // prepare already resets on first use. Avoid zeroing a large delay twice.
        if !self.clean {
            unsafe { (self.engine.reset)(self.raw.as_ptr()) }
        }
        self.clean = true;
        if let Some(out) = &mut self.midi_output {
            out.clear();
        }
        self.set_tempo(bpm)
    }
    pub(crate) fn capture_midi(&mut self, start: usize) -> Result<()> {
        let Some(out) = &mut self.midi_output else {
            return Ok(());
        };
        let mut batch = [0_u64; 640];
        // SAFETY: the shim writes at most batch.len() packed scalar events.
        let n = unsafe {
            (self.engine.read_midi)(self.raw.as_ptr(), batch.as_mut_ptr(), batch.len() as i32)
        };
        ensure!(
            n >= 0,
            "MIDI output overflow at frame {start}. Reduce event rate or block size"
        );
        ensure!(
            out.len() + n as usize <= 2_000_000,
            "MIDI render exceeds 2 million events"
        );
        out.extend(batch[..n as usize].iter().map(|&e| {
            [
                start + (e >> 24) as usize,
                ((e >> 16) & 255) as usize,
                ((e >> 8) & 255) as usize,
                (e & 255) as usize,
            ]
        }));
        Ok(())
    }
    pub fn set_tempo(&mut self, bpm: Option<f64>) -> Result<()> {
        ensure!(
            bpm.is_none_or(|v| (1.0..=1000.0).contains(&v)),
            "tempo must be 1..1000 BPM"
        );
        // Zero is the ABI sentinel for an unavailable host clock.
        unsafe { (self.engine.tempo)(self.raw.as_ptr(), bpm.unwrap_or(0.)) };
        Ok(())
    }
    pub fn read_observations(&self, out: &mut [f32]) -> usize {
        // SAFETY: the ABI writes at most out.len() initialized values.
        unsafe {
            (self.engine.observations)(self.raw.as_ptr(), out.as_mut_ptr(), out.len() as i32)
                as usize
        }
    }
    pub fn faults(&self) -> u64 {
        unsafe { (self.engine.faults)(self.raw.as_ptr()) }
    }
    pub(crate) fn position(&mut self, field: i32, a: f64, b: f64) {
        self.clean = false;
        // SAFETY: same object and lifetime as process, scalar arguments only.
        unsafe { (self.engine.position)(self.raw.as_ptr(), field, a, b) };
    }
    pub(crate) fn midi(&mut self, index: u16, value: f32) {
        self.clean = false;
        // SAFETY: same object and lifetime as process, scalar arguments only.
        unsafe { (self.engine.midi)(self.raw.as_ptr(), index.into(), value) };
    }
    #[inline]
    pub(crate) fn process_with_side(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        p: &[f32],
        tap: Option<(usize, &mut [f32], &mut [f32])>,
        side: &[crate::audio::Audio],
        offset: usize,
    ) {
        let mut keys = [ptr::null(); 8];
        for (bus, key) in side.iter().enumerate() {
            keys[2 * bus] = key.left[offset..][..l.len()].as_ptr();
            keys[2 * bus + 1] = key.right[offset..][..l.len()].as_ptr();
        }
        self.clean = false;
        assert!(
            l.len() == r.len() && l.len() <= i32::MAX as usize && p.len() == self.engine.parameters
        );
        let (a, b, i) = if let Some((index, a, b)) = tap {
            assert!(index < self.engine.taps && a.len() == l.len() && b.len() == l.len());
            (a.as_mut_ptr(), b.as_mut_ptr(), index as i32)
        } else {
            (ptr::null_mut(), ptr::null_mut(), -1)
        };
        // SAFETY: all buffers have the checked frame count. Exclusive slices prevent aliasing.
        unsafe {
            (self.engine.process)(
                self.raw.as_ptr(),
                l.as_mut_ptr(),
                r.as_mut_ptr(),
                l.len() as i32,
                p.as_ptr(),
                a,
                b,
                i,
                keys.as_ptr(),
            )
        }
    }
}
