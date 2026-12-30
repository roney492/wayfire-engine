//! What a game takes of the PC: its memory by kind, and the time that is its own, whatever else the PC is at.

use std::cell::Cell;

use crate::World;
use crate::render::Renderer;

thread_local! {
    /// What is being put on the card just now: the label of what is made there.
    static MAKING: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// The kinds that `memory` tells of, as they are labelled on the card.
pub(crate) const PICTURE: &str = "textures";
pub(crate) const MESH: &str = "meshes";
pub(crate) const TARGET: &str = "targets";
pub(crate) const PROBE: &str = "probes";

/// Have what `make` puts on the card counted as of this kind.
pub(crate) fn of_kind<T>(kind: &'static str, make: impl FnOnce() -> T) -> T {
    let was = MAKING.replace(Some(kind));
    let made = make();
    MAKING.set(was);
    made
}

/// The label for something made now that says nothing better of itself.
pub(crate) fn label(plain: Option<&'static str>) -> Option<&'static str> {
    MAKING.get().or(plain)
}

/// The words of `memory`, in MB.
pub(crate) type Figures = Vec<(&'static str, f32)>;

const MB: f32 = 1024.0 * 1024.0;

/// The memory of the card by kind, where it tells, then what the program holds for itself, and what it has in all.
pub(crate) fn memory(world: &World, renderer: &Renderer) -> Figures {
    let mut told = Vec::new();
    if let Some(report) = renderer.device.generate_allocator_report() {
        let of = |kind: &str| report.allocations.iter().filter(|a| a.name == kind).map(|a| a.size).sum::<u64>() as f32 / MB;
        let kinds = [PICTURE, MESH, TARGET, PROBE].map(of);
        told.extend(
            ["memory.textures", "memory.meshes", "memory.targets", "memory.probes"].into_iter().zip(kinds),
        );
        told.push(("memory.other", report.total_allocated_bytes as f32 / MB - kinds.iter().sum::<f32>()));
        // with what it has set aside and not used
        told.push(("memory.card", report.total_reserved_bytes as f32 / MB));
    }
    let meshes: usize = (world.meshes.iter())
        .map(|m| size_of_val(&*m.vertices) + size_of_val(&*m.indices) + m.stowed.as_ref().map_or(0, |s| s.held()))
        .sum();
    // what bends a body is there once for all who have it
    let bends: std::collections::BTreeMap<usize, usize> = world.meshes.iter().map(|m| m.pulled.held()).collect();
    told.push(("memory.held_meshes", (meshes + bends.values().sum::<usize>()) as f32 / MB));
    // a head of hair that several have is there once
    let hairs = world.meshes.iter().filter_map(|m| m.strands.as_ref()).map(|s| s.held());
    let (own, shared): (Vec<usize>, std::collections::BTreeMap<usize, usize>) = hairs.unzip();
    told.push(("memory.held_hair", (own.iter().sum::<usize>() + shared.values().sum::<usize>()) as f32 / MB));
    told.push(("memory.sounds", world.sounds.held() as f32 / MB));
    if let Some([program, resident]) = system::memory() {
        told.extend([("memory.program", program as f32 / MB), ("memory.resident", resident as f32 / MB)]);
    }
    told
}

impl Renderer {
    /// What `memory` tells with a picture of this size drawn, and all that it is drawn into still there: in play
    /// a step has followed, which lets go of what only the card needed.
    pub(crate) fn memory_drawn(&mut self, world: &mut World, width: u32, height: u32) -> Figures {
        self.fit(world);
        let out = crate::render::target(&self.device, (width, height), self.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let (color, depth) = (self.color_view(width, height), self.depth_view(width, height));
        self.draw(world, (width, height), &color, Some(&out.create_view(&Default::default())), None, &depth);
        self.overlay(world, &out);
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        world.spare();
        memory(world, self)
    }
}

/// Milliseconds that this thread has worked, and not waited or stood aside for another program.
///
/// A clock on the wall counts what the rest of the PC does as well: with every core taken, a step that works for
/// 5 ms may end 40 ms after it began. This is the time the system has let the thread run, so a slow step stays a
/// slow step and a busy PC makes none. (Cores that share a cache or run slower when all are busy still show, as a
/// few tenths more.)
pub(crate) fn own_ms() -> f64 {
    system::own_ms()
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use std::time::Instant;

    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct Counters {
        size: u32,
        faults: u32,
        peak_working_set: usize,
        working_set: usize,
        /// Kinds of quota, and of page file.
        others: [usize; 4],
        page_file: usize,
        peak_page_file: usize,
        private: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetCurrentThread() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32) -> i32;
        fn QueryThreadCycleTime(thread: *mut c_void, cycles: *mut u64) -> i32;
    }

    /// All that it has asked for, and what of that is in memory now.
    pub(super) fn memory() -> Option<[usize; 2]> {
        let size = size_of::<Counters>() as u32;
        let mut told = Counters { size, ..Default::default() };
        // SAFETY: the counters are laid out as the system has them, and of the size told
        let got = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut told, size) };
        (got != 0).then_some([told.private, told.working_set])
    }

    fn cycles() -> u64 {
        let mut cycles = 0;
        // SAFETY: this thread's own handle, and a number to write to
        unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
        cycles
    }

    pub(super) fn own_ms() -> f64 {
        static A_MS: OnceLock<f64> = OnceLock::new();
        let a_ms = A_MS.get_or_init(|| {
            // cycles to a millisecond of work: the most of some tries, as in the others something else ran too
            let one = || {
                let (began, from) = (Instant::now(), cycles());
                while began.elapsed().as_micros() < 500 {}
                (cycles() - from) as f64 / (began.elapsed().as_secs_f64() * 1000.0)
            };
            (0..20).map(|_| one()).fold(1.0, f64::max)
        });
        cycles() as f64 / a_ms
    }
}

#[cfg(all(unix, target_pointer_width = "64"))]
mod system {
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanos: i64,
    }

    unsafe extern "C" {
        fn clock_gettime(clock: i32, time: *mut Time) -> i32;
    }

    /// All that it has asked for and written to, in memory or swapped out, and what of that is in memory.
    pub(super) fn memory() -> Option<[usize; 2]> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let of = |name: &str| status.lines().find_map(|l| l.strip_prefix(name)?.trim().strip_suffix(" kB")?.parse::<usize>().ok());
        let resident = of("VmRSS:")? * 1024;
        Some([resident + of("VmSwap:").unwrap_or(0) * 1024, resident])
    }

    pub(super) fn own_ms() -> f64 {
        /// CLOCK_THREAD_CPUTIME_ID
        const OWN: i32 = if cfg!(target_vendor = "apple") { 16 } else { 3 };
        let mut time = Time { seconds: 0, nanos: 0 };
        // SAFETY: a clock every one of these systems has, and a time to write to
        unsafe { clock_gettime(OWN, &mut time) };
        time.seconds as f64 * 1000.0 + time.nanos as f64 / 1e6
    }
}

#[cfg(not(any(windows, all(unix, target_pointer_width = "64"))))]
mod system {
    pub(super) fn memory() -> Option<[usize; 2]> {
        None
    }

    /// With no such clock, the one on the wall.
    pub(super) fn own_ms() -> f64 {
        static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        BEGAN.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn waiting_is_no_time_of_its_own_and_work_is() {
        own_ms();
        let from = own_ms();
        std::thread::sleep(Duration::from_millis(60));
        let waited = own_ms() - from;
        assert!(waited < 10.0, "{waited} ms of its own in a sleep of 60");
        // work until 30 ms are done; a busy PC only makes that end later
        let (from, began) = (own_ms(), Instant::now());
        while own_ms() - from < 30.0 {}
        let wall = began.elapsed().as_secs_f64() * 1000.0;
        assert!(wall > 20.0, "30 ms of work in {wall} ms");
    }

    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn what_is_asked_for_is_told() {
        let before = system::memory().expect("told")[0];
        let held = std::hint::black_box(vec![1u8; 64 << 20]);
        let after = system::memory().expect("told")[0];
        assert!(after >= before + (48 << 20), "{before} and then {after}, with {} more", held.len());
    }

    #[test]
    fn a_kind_holds_while_it_is_made_and_no_longer() {
        assert_eq!(label(Some("own")), Some("own"));
        let within = of_kind(PROBE, || (of_kind(MESH, || label(None)), label(Some("own"))));
        assert_eq!((within, label(None)), ((Some(MESH), Some(PROBE)), None));
    }
}
