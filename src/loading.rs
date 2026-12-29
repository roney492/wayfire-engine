//! While a world is made: the window goes on answering the system, and the loading bar knows how far it has got.

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Instant;

/// How far making the world has got, as the game says: 0 to 1, in the bits of an `f32`.
static TOLD: AtomicU32 = AtomicU32::new(0);

/// Milliseconds between two answers to the system.
const EVERY: u128 = 50;

thread_local! {
    /// On the thread that has the window, as a world is made on it: when the system was last answered, and the
    /// longest that it has had to wait, in seconds.
    static ANSWERED: Cell<Option<(Instant, f32)>> = const { Cell::new(None) };
}

/// Say how far making the world has got, 0 to 1, as it is made: the loading bar goes there, and creeps on from there
/// until it is told more. A game that never says so has a bar that creeps all the way.
pub fn loading(share: f32) {
    TOLD.store(share.clamp(0.0, 1.0).to_bits(), Relaxed);
    breathe();
}

pub(crate) fn told() -> f32 {
    f32::from_bits(TOLD.load(Relaxed))
}

/// A world is about to be made on this thread, which has the window.
pub(crate) fn begins() {
    TOLD.store(0, Relaxed);
    ANSWERED.set(Some((Instant::now(), 0.0)));
}

/// It is made, and the window looks after itself again. Gives the longest the system had to wait, in seconds.
pub(crate) fn ends() -> f32 {
    ANSWERED.take().map_or(0.0, |(last, longest)| longest.max(last.elapsed().as_secs_f32()))
}

/// Let the system see that the window is alive: called by whatever a world is made with, and by a game in the midst
/// of long work of its own. A window that has asked for nothing in five seconds is "Not Responding" to Windows,
/// however busy it is.
pub fn breathe() {
    let Some((last, longest)) = ANSWERED.get() else { return };
    if last.elapsed().as_millis() < EVERY {
        return;
    }
    ANSWERED.set(Some((Instant::now(), longest.max(last.elapsed().as_secs_f32()))));
    // What other programs ask of the window is answered as we look, and what the player does stays in the queue
    // for when the world is there.
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PeekMessageW(message: *mut [usize; 6], window: isize, from: u32, to: u32, remove: u32) -> i32;
        }
        let mut message = [0; 6];
        // SAFETY: a MSG is 48 bytes, and nothing is taken off the queue
        unsafe { PeekMessageW(&mut message, 0, 0, 0, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_a_world_made_behind_a_window_answers_the_system_and_the_longest_wait_is_known() {
        breathe();
        assert_eq!(ends(), 0.0, "no window here");
        begins();
        for pause in [60, 200, 60] {
            std::thread::sleep(Duration::from_millis(pause));
            breathe();
        }
        let longest = ends();
        assert!((0.2..0.4).contains(&longest), "{longest}");
        assert_eq!(ends(), 0.0);
    }
}
