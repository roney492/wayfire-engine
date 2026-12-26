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
    /// Sticky, Toggle and Filter Keys: how each is read and set, how many words it takes, and
    /// where its flags are saved.
    pub const KINDS: [(u32, u32, usize, &str); 3] =
        [(0x3A, 0x3B, 2, "StickyKeys"), (0x34, 0x35, 2, "ToggleKeys"), (0x32, 0x33, 6, "Keyboard Response")];

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u16, size: *mut u32) -> i32;
    }

    /// The flags as the user's settings have them saved.
    pub fn saved(name: &str) -> Option<u32> {
        const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
        const TEXT: u32 = 2;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, value) = (wide(&format!("Control Panel\\Accessibility\\{name}")), wide("Flags"));
        let (mut data, mut size) = ([0u16; 16], 32u32);
        // SAFETY: `data` is `size` bytes and both names end in a nought
        let failed = unsafe { RegGetValueW(CURRENT_USER, key.as_ptr(), value.as_ptr(), TEXT, std::ptr::null_mut(), data.as_mut_ptr(), &mut size) };
        let text = String::from_utf16_lossy(&data);
        (failed == 0).then(|| text.trim_matches('\0').parse().ok())?
    }
}

impl Shortcuts {
    /// The flags of the three as Windows has them this moment, for the input log.
    pub fn now() -> [u32; 3] {
        #[allow(unused_mut)]
        let mut flags = [0; 3];
        #[cfg(windows)]
        for (flag, (get, _, words, _)) in flags.iter_mut().zip(system::KINDS) {
            let mut now = [4 * words as u32, 0, 0, 0, 0, 0];
            // SAFETY: `now` is as big as the structure asked for
            if unsafe { system::SystemParametersInfoW(get, now[0], now.as_mut_ptr(), 0) } != 0 {
                *flag = now[1];
            }
        }
        flags
    }

    /// The game has the focus.
    pub fn quiet(&mut self) {
        #[cfg(windows)]
        for (was, (get, set, words, name)) in self.was.iter_mut().zip(system::KINDS) {
            let size = 4 * words as u32;
            let mut now = [size, 0, 0, 0, 0, 0];
            // SAFETY: `now` is at least `size` bytes, laid out as the structure asked for is
            if was.is_none()
                && unsafe { system::SystemParametersInfoW(get, size, now.as_mut_ptr(), 0) } != 0
                && now[1] & ON == 0
                // what is saved is never written here, so after a game that was killed it still
                // says how things were
                && let saved = system::saved(name).unwrap_or(now[1])
                && let Some(flags) = quieted(saved)
            {
                *was = Some(now).map(|mut was| {
                    was[1] = saved;
                    was
                });
                now[1] = flags;
                unsafe { system::SystemParametersInfoW(set, size, now.as_mut_ptr(), 0) };
            }
        }
    }

    /// The focus has gone elsewhere: all as it was.
    pub fn restore(&mut self) {
        #[cfg(windows)]
        for (was, (_, set, ..)) in self.was.iter_mut().zip(system::KINDS) {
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

    #[cfg(windows)]
    #[test]
    fn the_saved_flags_can_be_read() {
        assert!(system::saved("StickyKeys").is_some());
    }
}
