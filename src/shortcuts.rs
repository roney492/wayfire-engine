//! Windows offers Sticky, Toggle and Filter Keys to whoever taps Shift five times or holds it for
//! eight seconds, which is what running in a game looks like; once one is on, Shift and the Windows
//! key can stay down in every program. Those offers are put away while the game has the focus and
//! brought back after. Somebody who has one of them on is left as they are, and nothing is written to
//! their settings. Nothing to do on other systems.

/// Whether it is in use, and the shortcut that turns it on and the question it then asks.
const ON: u32 = 1;
const OFFERED: u32 = 4 | 8;

/// The flags to set while playing, if they need changing at all.
fn quieted(flags: u32) -> Option<u32> {
    (flags & ON == 0 && flags & OFFERED != 0).then_some(flags & !OFFERED)
}

#[derive(Default)]
pub(crate) struct Shortcuts {
    /// Each as it was found, if it has been changed: its size in bytes, flags and the rest.
    was: [Option<[u32; 6]>; 3],
}

#[cfg(windows)]
mod system {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn SystemParametersInfoW(action: u32, size: u32, data: *mut u32, save: u32) -> i32;
    }
    /// Sticky, Toggle and Filter Keys: how each is read and set, and how many words it takes.
    pub const KINDS: [(u32, u32, usize); 3] = [(0x3A, 0x3B, 2), (0x34, 0x35, 2), (0x32, 0x33, 6)];
}

impl Shortcuts {
    /// The game has the focus.
    pub fn quiet(&mut self) {
        #[cfg(windows)]
        for (was, (get, set, words)) in self.was.iter_mut().zip(system::KINDS) {
            let size = 4 * words as u32;
            let mut now = [size, 0, 0, 0, 0, 0];
            // SAFETY: `now` is at least `size` bytes, laid out as the structure asked for is
            if was.is_none()
                && unsafe { system::SystemParametersInfoW(get, size, now.as_mut_ptr(), 0) } != 0
                && let Some(flags) = quieted(now[1])
            {
                *was = Some(now);
                now[1] = flags;
                unsafe { system::SystemParametersInfoW(set, size, now.as_mut_ptr(), 0) };
            }
        }
    }

    /// The focus has gone elsewhere: all as it was.
    pub fn restore(&mut self) {
        #[cfg(windows)]
        for (was, (_, set, _)) in self.was.iter_mut().zip(system::KINDS) {
            if let Some(mut was) = was.take() {
                // SAFETY: as it was read from the system
                unsafe { system::SystemParametersInfoW(set, was[0], was.as_mut_ptr(), 0) };
            }
        }
    }
}

impl Drop for Shortcuts {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_offer_is_put_away_and_one_in_use_is_left_alone() {
        // Sticky Keys as Windows comes, then in use, then with no shortcut to begin with
        assert_eq!(quieted(510), Some(498));
        assert_eq!(quieted(511), None);
        assert_eq!(quieted(498), None);
    }
}
