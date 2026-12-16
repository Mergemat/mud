# Implementation interfaces

Rust crate wave. All paths relative to /Volumes/Main/self/projects/wave. Single Cargo.toml owned by integration. No writes elsewhere for code. Build caches in target and .tools symlinks.

## src/compiler/mod.rs
Expose pub fn compile(path: &std::path::Path) -> Result<Compiled, Diagnostic>, compile_str(source: &str) -> Result<Compiled, Diagnostic>. Diagnostic implements Error + Serialize + Debug, fields code:String, message:String, file:String, line:usize, column:usize. Compiled pub fields header:String (whole generated C++17 header), name:String, code:String, params:Vec<Param>, observations:Vec<String>, view:Option<std::path::PathBuf> (resolved), tail_seconds:f64, symbols:serde_json::Value (array of objects with name, kind, type, file, line, column, deps string array for direct dependencies). Param Serialize Clone pub fields id:String, unit:String ("Float","Hz","ms","dB"), min:f32, max:f32, default:f32, smooth_ms:f32. Preserve parameter declaration order. Integration serializes all to metadata.json minus header, plus view path. Symbols should include locals and outputs.

## Generated kernel header kernel.hpp
Include guard. Defines wave::Kernel, default construction, void prepare(double sampleRate) resets DSP, void reset() noexcept clears state, void process(float* left, float* right, int frames, const float* params, float* tapL = nullptr, float* tapR = nullptr, int tap = -1) noexcept. Planar, in-place. right null means mono. params immutable actual (non-normalized) f32 values, declaration order, can be null if zero params. First block snaps to current values. Observations write planar taps per sample if tap index selected. Public uint64_t faults counter reset to 0 by reset. No JUCE includes. Integration generates the C ABI wrapper. 
## Host
Integration generates plugin.hpp alongside kernel.hpp with #include "kernel.hpp", namespace wave { struct Parameter { const char *id, *unit; float minimum, maximum, initial, smoothMs; }; inline constexpr std::array<Parameter,N> parameters; inline constexpr double tailSeconds; inline constexpr const char* editorHTML; } plus metadata.json. CMake invocation from integration via scripts/build-plugin.sh GEN_DIR NAME CODE OUT_DIR (all dirs absolute), cache root under .tools. Products under OUT_DIR/Name.{vst3,component,app}. Script owns codesign and copies, no install. 
## Editor bridge
Integration embeds a common JS bootstrap BEFORE view scripts. window.Wave has name, params (array of Param), values (object keyed id, actual numeric), begin(id), set(id,value), end(id), subscribe(callback) calling callback({values,peak:[l,r],scope:[...mono samples...]}) on new state. window.Wave is ready synchronously. Native host owns a JUCE 8 WebBrowserComponent using native integration. Host subscribes to JUCE backend event "waveEdit" with payload {type:"begin"|"set"|"end"|"ready",id:string,value:number}. Host emits "waveState" with {values,peak,scope}. Host loads editorHTML as its root via resource provider. Integration implements JS bridge, UI author only consumes window.Wave. 
## Lab
src/lab/mod.rs exports pub fn analyze(left:&[f32],right:&[f32],rate:u32)->anyhow::Result<serde_json::Value> (incl peak, rms, peak_dbfs, rms_dbfs, lufs, true_peak_dbtp, correlation, dc, clipped_samples, non_finite, centroid_hz). spectrum(samples:&[f32],rate:u32,fft_size:usize)->anyhow::Result<serde_json::Value>. response(impulse:&[f32],rate:u32,fft_size:usize)->anyhow::Result<serde_json::Value>. harmonics(samples:&[f32],rate:u32,fundamental:f64)->anyhow::Result<serde_json::Value>. compare(a:(&[f32],&[f32]),b:(&[f32],&[f32]),rate:u32)->anyhow::Result<serde_json::Value>. Integration owns WAV I/O, generation, stimulus, CLI and calling convention. Lab owns numeric analysis and tests.

## Integration CLI and service
Executable ./wave plus built target/release/wave. ./wave --help. The CLI prints compact text. Successful checks are silent. Pass --json for a JSON object on stdout including ok:true. Errors exit nonzero, JSON object on stderr with ok:false,error:{code,message,file,line,column} (last 3 only for source errors). Without --json errors are compact plain text. agent service ./wave serve reads newline JSON-RPC 2.0 from stdin and produces one response per line. Methods use object params. check, inspect, symbols, graph take {path:string}, paths relative cwd or absolute. check and inspect also accept {source:string} in-memory single file without includes. inspect returns metadata as top-level fields (name, code, symbols, params, observations, tail_seconds, view). Results in result, failures in error:{code:-32000,message:string,data:{code,message,file,line,column}}. Ping via capabilities method {}. Method run takes {args:string[]} CLI arguments and returns their JSON object. Node or Python adapters may launch via argv. No requirement to mutate through service.
```
./wave check FILE
./wave inspect FILE
./wave symbols FILE
./wave graph FILE
./wave affected FILE SYMBOL
./wave emit FILE --out DIR
./wave build FILE --out DIR
./wave ui FILE --out PATH.html
./wave render FILE [--input INPUT.wav | --signal sine|impulse|noise|sweep|silence|demo] [--seconds 2] [--freq 1000] [--amp 0.5] [--rate 48000] [--block 128] [--set id=number ...] [--tap NAME] --out PATH.wav
./wave generate SIGNAL --seconds 2 --rate 48000 --freq 1000 --amp 0.5 --out PATH.wav
./wave analyze PATH.wav
./wave spectrum PATH.wav --fft 4096
./wave spectrogram PATH.wav --fft 1024 --hop 256
./wave response FILE.wave --fft 8192 --rate 48000 [--set id=number ...]
./wave harmonics PATH.wav --freq 1000
./wave compare A.wav B.wav
./wave bench FILE --rate 48000 --block 128 --iterations 20000
./wave test FILE
./wave skill
```
analyze etc return their metrics as top-level keys. render returns {ok,frames,rate,output,metrics,faults,...}. All numeric values are actual parameter units, no suffix at CLI. Each --set consumes one assignment. Output WAV stereo f32. lab keys analyze includes peak,rms,lufs,true_peak_dbtp,rms_dbfs,peak_dbfs,correlation. response includes hz,magnitude_db,phase_deg,group_delay_samples arrays incl DC. fft sizes power of two 16..262144.
