//! macOS audio cadence. Only a disposable benchmark worker changes
//! policy. No plugin, DAW, server or process-wide scheduling settings change.
use anyhow::Result;

#[cfg(target_os = "macos")]
pub(super) fn thread_cpu_ns() -> u64 {
    // Darwin <time.h>. Read outside the wall timer, so time spent
    // querying the thread clock never reduces the measured processing time.
    const CLOCK_THREAD_CPUTIME_ID: u32 = 16;
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    // SAFETY: thread CPU time is a supported, monotonic Darwin clock.
    unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) }
}

pub(super) struct Pacer {
    #[cfg(target_os = "macos")]
    clock: mac::Clock,
    pub wake: Vec<u64>,
    pub finish: Vec<u64>,
}

impl Pacer {
    pub fn start(rate: u32, block: usize, iterations: usize) -> Result<Self> {
        // Touch the output storage before switching scheduling policy.
        #[cfg(target_os = "macos")]
        {
            let wake = vec![1; iterations];
            let finish = vec![1; iterations];
            let clock = mac::Clock::start(rate, block)?;
            Ok(Self {
                clock,
                wake,
                finish,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (rate, block, iterations);
            anyhow::bail!("--realtime requires macOS. Use --unpaced for consecutive callbacks.")
        }
    }

    #[cfg(target_os = "macos")]
    pub fn wait(&mut self, index: usize) -> Result<u64> {
        self.clock.wait(index)
    }
    #[cfg(not(target_os = "macos"))]
    pub fn wait(&mut self, _: usize) -> Result<u64> {
        unreachable!()
    }

    #[cfg(target_os = "macos")]
    pub fn record(&mut self, index: usize, wake: u64) {
        self.finish[index] = self.clock.elapsed_ns();
        self.wake[index] = wake;
    }
    #[cfg(not(target_os = "macos"))]
    pub fn record(&mut self, _: usize, _: u64) {
        unreachable!()
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use anyhow::{Result, ensure};
    use std::ffi::c_void;

    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }

    // Darwin SDK mach/thread_policy.h, mach/mach_time.h and pthread.h.
    const TIME_CONSTRAINT: u32 = 2;
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> i32;
        fn mach_absolute_time() -> u64;
        fn mach_wait_until(until: u64) -> i32;
        fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
        fn pthread_self() -> *mut c_void;
        fn pthread_mach_thread_np(thread: *mut c_void) -> u32;
        fn thread_policy_set(thread: u32, flavor: u32, policy: *const u32, count: u32) -> i32;
    }

    pub struct Clock {
        thread: u32,
        epoch: u64,
        target: u64,
        ticks_per_block: f64,
        ns_per_tick: f64,
    }
    impl Clock {
        pub fn start(rate: u32, block: usize) -> Result<Self> {
            let mut tb = Timebase { numer: 0, denom: 0 };
            // SAFETY: tb is the two-word output structure from mach_time.h.
            ensure!(
                unsafe { mach_timebase_info(&mut tb) } == 0 && tb.numer != 0 && tb.denom != 0,
                "macOS did not provide a clock timebase"
            );
            let ns_per_tick = tb.numer as f64 / tb.denom as f64;
            let period = block as f64 * 1e9 / rate as f64;
            ensure!(
                (50_000.0..=50_000_000.0).contains(&period),
                "Real-time scheduling requires a callback period from 50 µs to 50 ms. Use --unpaced to stress-test this block size and rate."
            );
            let ticks_per_block = period / ns_per_tick;
            let ticks = |ns: f64| (ns / ns_per_tick).round() as u32;
            // This is the scheduling request. The measured deadline is always
            // the entire host period. Don't request long uninterrupted runs.
            let constraint = period.min(10_000_000.0);
            let policy = [
                ticks(period),
                ticks((constraint * 0.6).max(50_000.0)),
                ticks(constraint),
                1,
            ];
            // Request interactive QoS on the disposable worker before
            // entering Mach time-constraint scheduling (Darwin sys/qos.h).
            const USER_INTERACTIVE: u32 = 0x21;
            // SAFETY: zero is a valid relative priority for this class.
            unsafe {
                pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
            }
            // SAFETY: pthread_self is live on this scoped worker. Its Mach
            // thread port is borrowed, and the policy consists of four words.
            let thread = unsafe { pthread_mach_thread_np(pthread_self()) };
            let status = unsafe { thread_policy_set(thread, TIME_CONSTRAINT, policy.as_ptr(), 4) };
            ensure!(
                status == 0,
                "macOS real-time scheduling failed ({status}). Use --unpaced for consecutive callbacks."
            );
            Ok(Self {
                thread,
                target: 0,
                epoch: unsafe { mach_absolute_time() },
                ticks_per_block,
                ns_per_tick,
            })
        }

        pub fn wait(&mut self, index: usize) -> Result<u64> {
            // Use one absolute timeline, including after a missed deadline.
            // Rounding each offset separately prevents drift at 44.1 kHz.
            self.target = self.epoch + ((index + 1) as f64 * self.ticks_per_block).round() as u64;
            // SAFETY: both clocks use the same Mach absolute timebase.
            let status = unsafe { mach_wait_until(self.target) };
            ensure!(status == 0, "macOS callback timer interrupted ({status})");
            Ok(self.elapsed_ns())
        }

        pub fn elapsed_ns(&self) -> u64 {
            let late = unsafe { mach_absolute_time() }.saturating_sub(self.target);
            (late as f64 * self.ns_per_tick).round() as u64
        }
    }
    impl Drop for Clock {
        fn drop(&mut self) {
            // SAFETY: restore the worker's standard policy before computing
            // statistics. The private thread also exits at the end of the row.
            unsafe {
                thread_policy_set(self.thread, 1, std::ptr::null(), 0);
            }
        }
    }
}
