//! Play a game from a text file and answer in text.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use rapier3d::glamx::{Quat, Vec2, Vec3, Vec4};
use rapier3d::prelude::Pose;

use crate::render::{Frame, Renderer, Stats, model_of};
use crate::soak::Soak;
use crate::watch::{Watch, moves::Moves};
use crate::window::dead_zone;
use crate::world::Eye;
use crate::{Input, World};

/// `println!`, but a reader that has gone, as with `| head`, ends nothing.
macro_rules! say {
    ($($line:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($line)*); }};
}

/// `eprintln!` in the same way.
macro_rules! complain {
    ($($line:tt)*) => {{ let _ = writeln!(std::io::stderr(), $($line)*); }};
}

/// When the program began, if it was started to play a script.
static BEGUN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

pub(crate) fn begun() {
    BEGUN.get_or_init(Instant::now);
}

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

pub(crate) enum Step {
    /// The keys and buttons held by name, for that many frames.
    Play(Input, Vec<String>, u32),
    /// The state line, or one value by name.
    Print(Option<String>),
    Look,
    /// What a frame of this size costs, drawn as the window draws it.
    Stats((u32, u32)),
    /// The memory held with a picture of this size drawn, by kind.
    Memory((u32, u32)),
    /// So many live frames, each a step and a picture, timed; and whether the camera goes once round.
    Bench(Input, Vec<String>, u32, bool),
    Listen,
    /// Measure how somebody moves from here on, write their joints down in a file, and measure their hands' way to a thing.
    Motion(String, Option<String>, Option<(String, Option<Vec3>)>),
    /// What the window's close button does.
    Close,
    /// A picture, at its size; drawn as the window draws it if `raw`.
    Shot(String, (u32, u32), bool),
    /// The camera placed by the script, or given back.
    Camera { line: usize, eye: Option<Eye> },
    /// The game's camera turned to a point, or to a name as `camera at` takes it.
    Aim { line: usize, name: Option<String>, at: Vec3 },
    Expect { line: usize, name: String, op: String, value: f32 },
    /// A thing put somewhere, turned so; and that turn as a yaw, for the player's camera.
    Put { line: usize, name: String, at: Vec3, turned: Quat, yaw: f32 },
    /// Somebody stood so far from another and facing them, so far round from the way that one faces, or
    /// from where the head is of one who lies.
    PutBy { line: usize, name: String, by: String, round: f32, far: f32 },
    /// The hour of the day, from now on.
    Hour(f32),
    /// Something for the game to know at its next step, by name.
    Tell(String, String),
    /// A post stood on the ground at x and z (see `world/cable.rs`).
    Post { name: String, x: f32, z: f32 },
    /// A cable hung between two posts, with so much slack if any is said.
    Cable { line: usize, name: String, from: String, to: String, slack: Option<f32> },
    /// A thing set burning so hard, or with 0 put out.
    Burn(String, f32),
    /// The lines of text and the pictures on screen.
    Read,
    /// Whether some line of text on screen holds these words.
    ExpectText { line: usize, text: String, there: bool },
    /// Whether the game's picture of this name is on screen.
    ExpectImage { line: usize, name: String, there: bool },
    /// The pointer, a stick (0 left, 1 right) and the wheel, as a hand would move them.
    Mouse(Option<Vec2>),
    /// A finger on a touch screen, down or moved to here, or with none lifted.
    Touch(u64, Option<Vec2>),
    Stick(usize, Vec2),
    Wheel(f32),
    /// The mouse moved, in its own counts, which turns the camera.
    Drag(Vec2),
    /// A key that may be down already goes down anew.
    Tap(String),
    /// The pixels of the window, those a screen's cutout takes at its left, top, right and bottom,
    /// and the seconds since 1970.
    Window(u32, u32),
    Insets([u32; 4]),
    Clock(u64),
    /// Whether the fingerprint is this.
    ExpectState { line: usize, state: u64 },
    Focus(bool),
    /// Settings of `world.quality`, name and value.
    Quality(Vec<(String, String)>),
    /// Random play for so many seconds, from a seed, with these keys; and the lines before it.
    Soak { seconds: u32, seed: u64, keys: Vec<String>, before: String },
    /// Frames with nothing held until the value compares so, `left` of them at most.
    Until { line: usize, name: String, op: String, value: f32, left: u32 },
    /// `--live` only: say where the world is, after this line of what was sent (0: after it all).
    Mark(usize),
}

fn expect(line: usize, name: &str, op: &str, value: &str) -> Option<Step> {
    if !["==", "!=", "<", "<=", ">", ">="].contains(&op) {
        return None;
    }
    let value = match value {
        "true" => 1.0,
        "false" => 0.0,
        v => v.parse().ok()?,
    };
    Some(Step::Expect { line, name: name.into(), op: op.into(), value })
}

/// Whether a window could give this name to a key or a button, so that a mistyped one is refused.
pub(crate) fn is_key(name: &str) -> bool {
    const NAMED: &str = "Escape Space Enter Tab Backspace Delete Insert Home End PageUp PageDown \
        ArrowUp ArrowDown ArrowLeft ArrowRight ShiftLeft ShiftRight ControlLeft ControlRight AltLeft \
        AltRight SuperLeft SuperRight CapsLock NumLock ScrollLock PrintScreen Pause ContextMenu \
        Backquote Minus Equal BracketLeft BracketRight Backslash IntlBackslash Semicolon Quote Comma \
        Period Slash NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadEnter \
        MouseLeft MouseRight MouseMiddle \
        PadSouth PadEast PadNorth PadWest PadC PadZ PadLeftTrigger PadLeftTrigger2 PadRightTrigger \
        PadRightTrigger2 PadSelect PadStart PadMode PadLeftThumb PadRightThumb PadDPadUp PadDPadDown \
        PadDPadLeft PadDPadRight";
    let one = |prefix, fits: fn(&u8) -> bool| {
        name.strip_prefix(prefix).is_some_and(|rest| matches!(rest.as_bytes(), [c] if fits(c)))
    };
    one("Key", u8::is_ascii_uppercase)
        || one("Digit", u8::is_ascii_digit)
        || one("Numpad", u8::is_ascii_digit)
        || (1..=24).any(|n| name == format!("F{n}"))
        || NAMED.split_whitespace().any(|known| known == name)
}

/// "1280x720"; pictures are drawn at twice the size, so no side may be over 4096.
fn picture_size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    let side = |s: &str| s.parse().ok().filter(|n| (1..=4096).contains(n));
    Some((side(width)?, side(height)?))
}

pub(crate) fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    // PowerShell and Notepad may start a file with a byte-order mark
    for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line_number = number + 1;
        let bad = || format!("line {line_number}: cannot read \"{}\"", line.trim());
        // words in quotes may hold spaces and #, so they are taken out before the comment is cut
        let (code, quoted) = match line.split_once('"') {
            Some((before, rest)) if !before.contains('#') => match rest.split_once('"') {
                Some((quoted, after)) => (before, Some((quoted, after.split('#').next().unwrap_or("").trim()))),
                None => return Err(bad()),
            },
            _ => (line.split('#').next().unwrap_or(""), None),
        };
        let mut words: Vec<&str> = code.split_whitespace().collect();
        if let Some((quoted, after)) = quoted {
            match (words.as_slice(), after) {
                (["expect", "text"] | ["expect", "no", "text"], "") => {
                    let there = words.len() == 2;
                    steps.push(Step::ExpectText { line: line_number, text: quoted.into(), there });
                    continue;
                }
                (["expect", "image"] | ["expect", "no", "image"], "") => {
                    let there = words.len() == 2;
                    steps.push(Step::ExpectImage { line: line_number, name: quoted.into(), there });
                    continue;
                }
                // a name with spaces
                (["shot"] | ["put"], _) => {
                    words.push(quoted);
                    words.extend(after.split_whitespace());
                }
                _ => return Err(bad()),
            }
        }
        let number = |word: &str| word.parse::<f32>().ok().filter(|n| n.is_finite()).ok_or_else(bad);
        let step = match words.as_slice() {
            [] => continue,
            ["print"] => Step::Print(None),
            ["print", name] => Step::Print(Some(name.to_string())),
            ["wait", "until", name, op, value, most @ ..] if most.len() <= 1 => {
                let Some(Step::Expect { line, name, op, value }) = expect(line_number, name, op, value) else {
                    return Err(bad());
                };
                let left = most.first().map_or(Ok(3600), |n| n.parse().map_err(|_| bad()))?;
                Step::Until { line, name, op, value, left }
            }
            ["look"] => Step::Look,
            ["stats"] => Step::Stats((1280, 720)),
            ["stats", size] => Step::Stats(picture_size(size).ok_or_else(bad)?),
            ["memory"] => Step::Memory((1920, 1080)),
            ["memory", size] => Step::Memory(picture_size(size).ok_or_else(bad)?),
            ["bench", keys, frames] => {
                let around = *keys == "around";
                let keys = if around { "wait" } else { keys };
                // a line of play, and not one that only looks like it, such as `turn 90`
                match parse(&format!("{keys} {frames}")).ok().as_deref() {
                    Some([Step::Play(input, held, n)]) if *n > 0 && n.to_string() == *frames => {
                        Step::Bench(*input, held.clone(), *n, around)
                    }
                    _ => return Err(bad()),
                }
            }
            ["listen"] => Step::Listen,
            ["read"] => Step::Read,
            ["motion", name, rest @ ..] => {
                let at = rest.iter().position(|&w| w == "to").unwrap_or(rest.len());
                let file = match rest[..at] {
                    [] => None,
                    [file] => Some(file.to_string()),
                    _ => return Err(bad()),
                };
                let to = match rest[at..] {
                    [] => None,
                    [_, thing] => Some((thing.to_string(), None)),
                    [_, thing, x, y, z] => Some((thing.to_string(), Some(Vec3::new(number(x)?, number(y)?, number(z)?)))),
                    _ => return Err(bad()),
                };
                Step::Motion(name.to_string(), file, to)
            }
            ["close"] => Step::Close,
            ["mouse", "off"] => Step::Mouse(None),
            ["touch", id, "off"] => Step::Touch(id.parse().map_err(|_| bad())?, None),
            ["touch", id, x, y] => Step::Touch(id.parse().map_err(|_| bad())?, Some(Vec2::new(number(x)?, number(y)?))),
            ["mouse", x, y] => Step::Mouse(Some(Vec2::new(number(x)?, number(y)?))),
            ["drag", x, y] => Step::Drag(Vec2::new(number(x)?, number(y)?)),
            ["tap", key] if is_key(key) => Step::Tap(key.to_string()),
            ["roll", notches] => Step::Wheel(number(notches)?),
            ["window", size] => {
                let (width, height) = size.split_once('x').ok_or_else(bad)?;
                let side = |s: &str| s.parse().ok().filter(|n| (1..=16384).contains(n)).ok_or_else(bad);
                Step::Window(side(width)?, side(height)?)
            }
            ["insets", left, top, right, bottom] => {
                let side = |s: &str| s.parse().map_err(|_| bad());
                Step::Insets([side(left)?, side(top)?, side(right)?, side(bottom)?])
            }
            ["clock", seconds] => Step::Clock(seconds.parse().map_err(|_| bad())?),
            ["expect", "state", state] => {
                Step::ExpectState { line: line_number, state: u64::from_str_radix(state, 16).map_err(|_| bad())? }
            }
            ["stick", side @ ("left" | "right"), x, y] => {
                Step::Stick(usize::from(*side == "right"), dead_zone(number(x)?, number(y)?))
            }
            // as it was read, with nothing taken off for the dead zone
            ["stick", side @ ("left" | "right"), x, y, "exact"] => {
                Step::Stick(usize::from(*side == "right"), Vec2::new(number(x)?, number(y)?))
            }
            ["quality", settings @ ..] if !settings.is_empty() => {
                let pairs = settings.iter().map(|word| word.split_once('=').filter(|(name, value)| crate::Quality::default().set(name, value)));
                let pairs: Option<Vec<_>> = pairs.map(|pair| pair.map(|(name, value)| (name.to_string(), value.to_string()))).collect();
                Step::Quality(pairs.ok_or_else(bad)?)
            }
            ["focus", state @ ("on" | "off")] => Step::Focus(*state == "on"),
            // like `turn`, it takes a frame, which is the one that sees it
            ["wheel", notches] => {
                steps.push(Step::Wheel(number(notches)?));
                Step::Play(Input::default(), Vec::new(), 1)
            }
            ["put", name, "by", by, round, far] => {
                Step::PutBy { line: line_number, name: name.to_string(), by: by.to_string(), round: number(round)?.to_radians(), far: number(far)? }
            }
            ["put", name, x, y, z, turn @ ..] if turn.len() <= 1 => {
                let at = Vec3::new(number(x)?, number(y)?, number(z)?);
                let yaw = turn.first().map_or(Ok(0.0), |d| number(d))?.to_radians();
                Step::Put { line: line_number, name: name.to_string(), at, turned: Quat::from_rotation_y(yaw), yaw }
            }
            ["put", name, x, y, z, a, b, c, w] => {
                let at = Vec3::new(number(x)?, number(y)?, number(z)?);
                let turned = Quat::from_xyzw(number(a)?, number(b)?, number(c)?, number(w)?);
                if turned.length_squared() < 0.01 {
                    return Err(bad());
                }
                let turned = turned.normalize();
                let ahead = turned * Vec3::Z;
                Step::Put { line: line_number, name: name.to_string(), at, turned, yaw: ahead.x.atan2(ahead.z) }
            }
            ["hour", hour] => Step::Hour(number(hour)?.rem_euclid(24.0)),
            ["tell", name, what] => Step::Tell(name.to_string(), what.to_string()),
            ["post", name, x, z] => Step::Post { name: name.to_string(), x: number(x)?, z: number(z)? },
            ["cable", name, from, to, slack @ ..] if slack.len() <= 1 => {
                let slack = slack.first().map(|s| number(s)).transpose()?;
                Step::Cable { line: line_number, name: name.to_string(), from: from.to_string(), to: to.to_string(), slack }
            }
            ["burn", name, heat] => Step::Burn(name.to_string(), number(heat)?),
            ["shot", file, rest @ ..] => {
                let (rest, raw) = match rest {
                    [rest @ .., "raw"] => (rest, true),
                    _ => (rest, false),
                };
                let size = match rest {
                    [] => (WIDTH, HEIGHT),
                    [size] => picture_size(size).ok_or_else(bad)?,
                    _ => return Err(bad()),
                };
                Step::Shot(file.to_string(), size, raw)
            }
            ["aim", name] => Step::Aim { line: line_number, name: Some(name.to_string()), at: Vec3::ZERO },
            ["aim", x, y, z] => Step::Aim { line: line_number, name: None, at: Vec3::new(number(x)?, number(y)?, number(z)?) },
            ["camera", "follow"] => Step::Camera { line: line_number, eye: None },
            ["camera", "at", name, yaw, pitch, far] => {
                let eye = Eye::At(name.to_string(), number(yaw)?.to_radians(), number(pitch)?.to_radians(), number(far)?);
                Step::Camera { line: line_number, eye: Some(eye) }
            }
            ["camera", x, y, z, tx, ty, tz] => {
                let from = Vec3::new(number(x)?, number(y)?, number(z)?);
                let to = Vec3::new(number(tx)?, number(ty)?, number(tz)?);
                Step::Camera { line: line_number, eye: Some(Eye::Fixed(from, to)) }
            }
            ["soak", seconds, seed, keys @ ..] if keys.len() <= 1 => {
                let keys: Vec<String> = keys.iter().flat_map(|k| k.split('+')).map(String::from).collect();
                if !keys.iter().all(|k| is_key(k)) {
                    return Err(bad());
                }
                let before = text.trim_start_matches('\u{feff}').lines().take(line_number - 1).map(|l| format!("{}\n", l.trim_end())).collect();
                let (seconds, seed) = (seconds.parse().map_err(|_| bad())?, seed.parse().map_err(|_| bad())?);
                Step::Soak { seconds, seed, keys, before }
            }
            ["turn", degrees] => {
                let turn = number(degrees)?.to_radians();
                Step::Play(Input { turn, ..Default::default() }, Vec::new(), 1)
            }
            ["expect", name, value] => expect(line_number, name, "==", value).ok_or_else(bad)?,
            ["expect", name, op, value] => expect(line_number, name, op, value).ok_or_else(bad)?,
            [keys, frames] => {
                let (mut input, mut held) = (Input::default(), Vec::new());
                for key in keys.split('+') {
                    match key {
                        "wait" => {}
                        "forward" => input.forward = 1.0,
                        "back" => input.forward = -1.0,
                        "right" => input.right = 1.0,
                        "left" => input.right = -1.0,
                        "run" => input.run = true,
                        "jump" => input.jump = true,
                        "dive" => input.dive = true,
                        name if is_key(name) => held.push(name.to_string()),
                        _ => return Err(bad()),
                    }
                }
                Step::Play(input, held, frames.parse().map_err(|_| bad())?)
            }
            _ => return Err(bad()),
        };
        steps.push(step);
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Mat4, Vec3};

    use crate::{Terrain, World};

    #[test]
    fn a_new_warning_fails_a_script_file_and_an_accepted_one_does_not() {
        let folder = std::env::temp_dir().join(format!("wayfire-warnings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("crowd.txt");
        std::fs::write(&script, "wait 3\n").unwrap();
        let world = || {
            let mut world = World::new();
            world.add_box("crowd", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
            world.set_bones("crowd", vec![Mat4::IDENTITY; crate::render::POSABLE + 1]);
            world
        };
        use super::Accept;
        assert_eq!(super::run_file(world(), &script, Accept::No, true), 1, "a warning nobody accepted");
        assert_eq!(super::run_file(world(), &script, Accept::Less, true), 1);
        assert!(!folder.join("crowd.warnings").exists(), "--accept adds no line");
        assert_eq!(super::run_file(world(), &script, Accept::New, true), 0);
        assert_eq!(std::fs::read_to_string(folder.join("crowd.warnings")).unwrap(), "posed\n");
        assert_eq!(super::run_file(world(), &script, Accept::No, true), 0, "accepted");
        // a script that judges its warnings is left to do so
        std::fs::remove_file(folder.join("crowd.warnings")).unwrap();
        std::fs::write(&script, "wait 3\nexpect warnings 1\n").unwrap();
        assert_eq!(super::run_file(world(), &script, Accept::No, true), 0);
        // one kind judged leaves the others to the list
        std::fs::write(&script, "wait 3\nexpect warnings.posed 1\n").unwrap();
        assert_eq!(super::run_file(world(), &script, Accept::No, true), 0);
        std::fs::write(&script, "wait 3\nexpect warnings.clip 0\n").unwrap();
        assert_eq!(super::run_file(world(), &script, Accept::No, true), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_script_presses_keys_and_buttons() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        for sound in ["tap", "down"] {
            world.add_sound(sound, ["a.wav"]);
        }
        world.on_step(|w| {
            if w.pressed("KeyE") {
                w.play("tap", Vec3::ZERO, 1.0);
            }
            if w.held("PadStart") {
                w.play("down", Vec3::ZERO, 1.0);
            }
        });
        // pressed once however long it is held, over two lines as well, and again after a let go
        let script = "wait 30\nKeyE 10\nKeyE+F5 10\nexpect heard.tap 1\nwait 1\nKeyE 1\nexpect heard.tap 2\n\
                      expect heard.down 0\nPadStart 5\nwait 5\nexpect heard.down 5\n\
                      KeyW 60\nexpect z > 1.7\nPadSouth 1\nwait 10\nexpect grounded false";
        assert_eq!(super::run_script(world, script), 0);
    }

    #[test]
    fn a_script_takes_the_focus_away_and_gives_it_back() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        world.on_step(|w| w.paused |= !w.focused());
        let script = "expect focused true\nKeyE 5\nfocus off\nwait 1\nexpect focused false\nexpect paused true\n\
                      focus on\nexpect focused true";
        assert_eq!(super::run_script(world, script), 0);
    }

    #[test]
    fn a_script_says_what_a_phones_cutout_takes_and_a_game_reads_it_in_its_own_units() {
        let mut world = World::new();
        assert_eq!(world.insets(), [0.0; 4]);
        world.on_step(|w| {
            let [left, top, right, bottom] = w.insets();
            for (name, units) in [("left", left), ("top", top), ("right", right), ("bottom", bottom)] {
                w.report(name, units);
            }
        });
        // a window twice 720 high has two pixels to a unit
        let script = "window 3200x1440\ninsets 160 0 80 40\nwait 1\nexpect left 80\nexpect top 0\nexpect right 40\nexpect bottom 20\n\
                      insets 0 0 0 0\nwait 1\nexpect left 0";
        assert_eq!(super::run_script(world, script), 0);
        assert_eq!(super::run_script(World::new(), "insets 1 2 3"), 2, "four numbers");
    }

    #[test]
    fn more_posed_bones_than_can_be_drawn_is_warned_of() {
        let mut world = World::new();
        world.add_box("crowd", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
        world.set_bones("crowd", vec![Mat4::IDENTITY; crate::render::POSABLE + 1]);
        assert_eq!(super::run_script(world, "wait 3\nexpect warnings.posed 1\nexpect warnings 1"), 0);
    }

    #[test]
    fn print_shows_what_the_game_reports() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        world.report("score", 3.0);
        world.report("clips", 9.0);
        let line = super::state(&world);
        assert!(line.ends_with("clips=0.000 score=3.000"), "{line}");
        assert_eq!((world.value("score"), world.value("clips")), (Some(3.0), Some(0.0)));
    }

    #[test]
    fn a_script_waits_until_a_value_is_so_and_prints_any() {
        let world = || {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(8, 1.0, |_, _| 0.0));
            world
        };
        let run = |text: &str| super::run_script(world(), text);
        assert_eq!(run("wait until frame >= 20\nprint frame\nexpect frame 20"), 0);
        assert_eq!(run("wait until frame > 100 5\nexpect frame 5"), 1, "given up after five frames");
        assert_eq!(run("print nothing"), 2);
        assert_eq!(run("wait until frame 5"), 2, "the comparison is wanted");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn stats_draws_as_the_window_does() {
        let mut world = World::new();
        world.add_box("box", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
        let mut renderer = None;
        let (counts, line) = super::stats(&mut renderer, &world, (64, 64)).expect("a renderer");
        assert!(counts.triangles >= 12 && line.contains("size=64x64 samples=1"), "{line}");
        // where a card can time its passes, those of a steady frame come to no more than the whole of it: far
        // shadows are drawn only when the view has moved on, and in software the times are too uneven to add up
        let ms = |name: &str| line.split(' ').find_map(|w| w.strip_prefix(name)?.strip_prefix('=')?.parse::<f32>().ok());
        if let Some(scene) = ms("scene_ms").filter(|_| !line.contains("software=true")) {
            let passes = scene + ["shadow_ms", "corners_ms", "smooth_ms"].map(|n| ms(n).expect(n)).iter().sum::<f32>();
            assert!(passes <= ms("ms").unwrap() + 0.5, "{line}");
        }
    }

    #[test]
    fn scripts_are_read_or_refused_whole() {
        let steps = super::parse("expect grounded true\nexpect z > 1 # note\nforward+run 3\nturn 90").unwrap();
        assert_eq!(steps.len(), 4);
        assert_eq!(super::parse("\u{feff}wait 1").unwrap().len(), 1);
        assert!(super::parse("wait 1\nfly 3").is_err());
        assert!(super::parse("expect z ~ 1").is_err());
        assert!(super::parse("listen\nexpect heard.knock > 0\nexpect loop.wind >= 0.1").is_ok());
        assert!(super::parse("shot a.png 1280x720\nshot a.png raw\nshot a.png 64x64 raw").is_ok());
        assert!(super::parse("stats\nstats 1920x1080").is_ok() && super::parse("stats big").is_err());
        assert!(super::parse("turn nan").is_err() && super::parse("turn inf").is_err());
        let quoted = super::parse("shot \"my file.png\" 640x360 raw  # two words").unwrap();
        assert!(matches!(quoted.as_slice(), [super::Step::Shot(file, (640, 360), true)] if file == "my file.png"));
        assert!(super::parse("shot \"a.png\" \"b.png\"").is_err());
        assert!(super::parse("camera follow\ncamera at anna 90 -20 3\ncamera 0 1 2 3 4 5").is_ok());
        assert!(super::parse("camera at anna 90").is_err() && super::parse("shot a.png raw 64x64").is_err());
        assert!(super::parse("forward+KeyE+Digit1+F12+Space+MouseLeft+PadDPadUp 3").is_ok());
        for wrong in ["KeyEE 1", "Keye 1", "F25 1", "PadA 1", "Shift 1"] {
            assert!(super::parse(wrong).is_err(), "{wrong}");
        }
        assert!(super::parse("shot a.png 1280").is_err() && super::parse("shot a.png 0x720").is_err());
        let menu = "read\nexpect text \"New game\" # note\nexpect no text \"Wave #2\"\nmouse 640 360\n\
                    stick left 0 -1\nstick right 0.5 0\nwheel -1\nexpect quit false\nexpect free_mouse 1";
        assert_eq!(super::parse(menu).unwrap().len(), 10);
        for wrong in [
            "expect text New", "expect text \"New", "expect text \"a\" b", "print \"a\"", "mouse 1", "mouse a 2",
            "stick up 0 1", "stick left 0", "wheel up", "mouse nan 0",
        ] {
            assert!(super::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_script_puts_a_thing_somewhere() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let script = "wait 10\nput player 4 0 -4 90\nexpect x 4\nexpect z -4\nwait 1\nforward 60\n\
                      expect x > 5\nexpect z -4\nexpect camera.yaw 90\nexpect facing 90";
        assert_eq!(super::run_script(world, script), 0);
        assert!(super::parse("put a 1 2").is_err() && super::parse("put a 1 2 3 4 5").is_err());
        assert_eq!(super::run_script(World::new(), "put nobody 0 0 0"), 2);
        // and beside somebody, facing them: on the right of one who faces +Z is -X
        let mut two = World::new();
        two.add_player(Vec3::ZERO, 0.0);
        two.add_walker("anna", Vec3::new(3.0, 0.0, 1.0), 0.0);
        assert_eq!(super::run_script(two, "put player by anna -90 2\nexpect x 1\nexpect z 1\nprint"), 0);
        assert_eq!(super::run_script(World::new(), "put player by nobody 0 1"), 2);
    }

    /// A menu as a game would write one, worked by keys, pad, stick, wheel and mouse.
    #[test]
    fn a_script_works_a_menu() {
        use crate::Controls;
        use crate::math::Vec2;

        const LINES: [&str; 3] = ["Resume", "Settings # 2", "Quit game"];
        fn menu() -> World {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
            world.add_player(Vec3::ZERO, 0.0);
            world.keeps_escape = true;
            let (mut open, mut picked, mut pushed, mut chosen) = (false, 0, false, String::new());
            world.on_step(move |w| {
                if w.pressed("Escape") {
                    open = !open;
                    w.free_mouse = open;
                    w.controls = Controls { on: !open, ..Default::default() };
                }
                w.draw_text("Health 100", Vec2::new(20.0, 20.0), 24.0, [1.0; 4]);
                if !open {
                    return w.draw_text(&chosen, Vec2::new(20.0, 60.0), 24.0, [1.0; 4]);
                }
                let stick = w.left_stick().y;
                let down = w.pressed("ArrowDown") || w.pressed("PadDPadDown") || w.wheel() < 0.0 || (stick < -0.5 && !pushed);
                pushed = stick < -0.5;
                picked = (picked + usize::from(down)) % LINES.len();
                let mut choose = w.pressed("Enter") || w.pressed("PadSouth");
                w.draw_rect(Vec2::ZERO, w.screen(), [0.0, 0.0, 0.0, 0.6]);
                for (i, label) in LINES.iter().enumerate() {
                    let size = w.text_size(label, 32.0);
                    let at = Vec2::new((w.screen().x - size.x) * 0.5, 300.0 + 60.0 * i as f32);
                    if w.mouse().is_some_and(|m| m.cmpge(at).all() && m.cmplt(at + size).all()) {
                        picked = i;
                        choose |= w.pressed("MouseLeft");
                    }
                    let mark = if picked == i { "> " } else { "" };
                    w.draw_text(&format!("{mark}{label}"), at, 32.0, [1.0; 4]);
                }
                if choose {
                    chosen = format!("chose {picked}");
                    if picked == 2 {
                        w.quit();
                    }
                }
                w.draw_text(&chosen, Vec2::new(20.0, 60.0), 24.0, [1.0; 4]);
            });
            world
        }

        let script = "wait 30\nexpect text \"Health 100\"\nexpect no text \"Resume\"\nexpect free_mouse false\n\
                      Escape 1\nexpect free_mouse true\nexpect text \"> Resume\"\n\
                      ArrowDown 1\nexpect text \"> Settings # 2\" # a comment\nwait 1\nPadDPadDown 1\n\
                      expect text \"> Quit\"\nwheel -1\nexpect text \"> Resume\"\nstick left 0 -1\nwait 30\n\
                      expect text \"> Settings\"\nstick left 0 0\nwait 1\nPadSouth 1\nwait 1\nexpect text \"chose 1\"\n\
                      KeyW 30\nexpect z 0\nmouse 640 316\nwait 1\nexpect text \"> Resume\"\nMouseLeft 1\nwait 1\n\
                      expect text \"chose 0\"\nread\nEscape 1\nexpect no text \"Resume\"\nKeyW 30\nexpect z > 0.5\n\
                      Escape 1\nmouse 640 436\nwait 1\nexpect quit false\nMouseLeft 1\nexpect quit true\n\
                      wait 500\nexpect frame < 140\nexpect text \"chose 2\"";
        assert_eq!(super::run_script(menu(), script), 0);
        // and a line that is not there, or one that should not be, fails the run
        assert_eq!(super::run_script(menu(), "wait 1\nexpect text \"Resume\""), 1);
        assert_eq!(super::run_script(menu(), "wait 1\nexpect no text \"Health\""), 1);
    }
}

/// Returns the exit code: 0 all expects held, 1 one did not, 2 the script cannot be run.
pub fn run_script(world: World, text: &str) -> i32 {
    match parse(text) {
        Ok(steps) => play(world, steps),
        Err(e) => {
            complain!("{e}");
            2
        }
    }
}

/// What a run may write to its list of accepted warnings.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Accept {
    No,
    /// Only for the list to shrink: what no longer happens is taken out and measures are lowered.
    Less,
    /// All that this run warns of.
    New,
}

/// How many times the measure it was accepted at a warning may reach before it fails the run.
const WORSE: f32 = 1.2;

/// `run_script` for a script in a file, where a warning fails the run too: one that is not listed
/// in the file of the same name ending `.warnings`, or one over `WORSE` times the measure listed with
/// it, unless the script has an `expect warnings` of its own and so judges them itself. A line there
/// with no measure accepts any. Without `pictures`, `look` and `shot` are skipped.
pub(crate) fn run_file(world: World, path: &Path, accept: Accept, pictures: bool) -> i32 {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            complain!("cannot read {}: {e}", path.display());
            return 2;
        }
    };
    let steps = match parse(&text) {
        Ok(steps) => steps,
        Err(e) => {
            complain!("{e}");
            return 2;
        }
    };
    // `expect warnings` judges them all, and `expect warnings.slide` those of that kind
    let judged: Vec<String> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Expect { name, .. } => name.strip_prefix("warnings").map(String::from),
            _ => None,
        })
        .collect();
    let mut found = BTreeMap::new();
    let code = play_noting(world, steps, &mut found, pictures);
    // a run cut short says nothing of what has gone, and a wholly judged one has no use for a list
    if judged.iter().any(String::is_empty) || code == 2 {
        return code;
    }
    let list = path.with_extension("warnings");
    let mut known = accepted(&std::fs::read_to_string(&list).unwrap_or_default());
    let listed = |name: &String| !judged.iter().any(|kind| name.split(' ').next() == kind.strip_prefix('.'));
    found.retain(|name, _| listed(name));
    known.retain(|name, _| listed(name));
    let line = |name: &str, measure: Option<f32>| measure.map_or(name.to_string(), |m| format!("{name} {m}"));
    let mut bad = false;
    if accept != Accept::New {
        for (name, &now) in &found {
            match known.get(name) {
                None => say!("new warning: {}", line(name, now)),
                Some(&was) => match was.zip(now) {
                    Some((was, now)) if now > was * WORSE => say!("worse warning: {name} {now}, accepted at {was}"),
                    _ => continue,
                },
            }
            bad = true;
        }
    }
    if accept == Accept::No {
        for name in known.keys().filter(|name| !found.contains_key(*name)) {
            say!("gone: {name} (take it out of {})", list.display());
        }
        return code.max(i32::from(bad));
    }
    let lines: String = found
        .iter()
        .filter_map(|(name, &now)| match (accept, known.get(name)) {
            (Accept::New, _) => Some(line(name, now)),
            (_, Some(&was)) => Some(line(name, was.zip(now).map(|(was, now)| was.min(now)).or(was).or(now))),
            (_, None) => None,
        })
        .map(|line| line + "\n")
        .collect();
    if bad {
        say!("only --accept-new adds lines or raises a measure");
    }
    let written =
        if lines.is_empty() { std::fs::remove_file(&list).or(Ok(())) } else { std::fs::write(&list, lines) };
    match written {
        Ok(()) => code.max(i32::from(bad)),
        Err(e) => {
            complain!("cannot write {}: {e}", list.display());
            2
        }
    }
}

/// The lines of a list of accepted warnings: what each is of, and the measure if it has one.
fn accepted(list: &str) -> BTreeMap<String, Option<f32>> {
    let measured = |line: &str| {
        let (name, measure) = line.rsplit_once(' ')?;
        Some((name.to_string(), Some(measure.parse().ok()?)))
    };
    let lines = list.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.map(|l| measured(l).unwrap_or_else(|| (l.to_string(), None))).collect()
}

/// How bad a warning says it is, where it says.
fn measure(rest: &str) -> Option<f32> {
    let of = |word: &str| ["per_metre=", "degrees=", "depth="].iter().find_map(|key| word.strip_prefix(key)?.parse().ok());
    rest.split(' ').find_map(of)
}

/// What a warning is of, whenever and wherever it is told: its kind, and what it names.
fn named(kind: &str, rest: &str) -> String {
    let names = rest.split(' ').filter(|word| word.starts_with("a=") || word.starts_with("b="));
    std::iter::once(kind).chain(names).collect::<Vec<_>>().join(" ")
}

/// `run_script` for steps that may still be on their way, as those of `--live` are.
pub(crate) fn play(world: World, steps: impl IntoIterator<Item = Step>) -> i32 {
    play_noting(world, steps, &mut BTreeMap::new(), true)
}

fn play_noting(
    mut world: World,
    steps: impl IntoIterator<Item = Step>,
    noted: &mut BTreeMap<String, Option<f32>>,
    pictures: bool,
) -> i32 {
    // Only pictures need the graphics card, so a physics-only script stays small.
    let mut renderer: Option<Renderer> = None;
    let mut as_window: Option<Renderer> = None;
    let (mut expects, mut failed) = (0, 0);
    // how many warnings of each kind
    let mut warned: BTreeMap<&str, u32> = BTreeMap::new();
    let mut watch = Watch::default();
    let mut reported = std::collections::BTreeSet::new();
    let mut cost = None;
    // the slowest step since that was last asked for, and its frame
    let mut slowest = (0.0f32, 0);
    let mut steps = steps.into_iter();
    // the lines a soak has thought of come before those of the script that are left
    let (mut soak, mut thought): (Option<Soak>, VecDeque<Step>) = (None, VecDeque::new());
    if let Some(began) = BEGUN.get() {
        say!("start seconds={:.1} own={:.1}", began.elapsed().as_secs_f32(), crate::cost::own_ms() / 1000.0);
    }
    let mut made = world.made;
    loop {
        if thought.is_empty()
            && let Some(soaking) = &mut soak
        {
            match soaking.next(&world) {
                Ok(lines) => thought = parse(&lines).expect("a soak writes what can be read").into(),
                Err(told) => {
                    say!("{told}");
                    soak = None;
                }
            }
        }
        let Some(step) = thought.pop_front().or_else(|| steps.next()) else { break };
        let step = &step;
        // another world's meshes are on the card
        if made != world.made {
            (made, renderer, as_window) = (world.made, None, None);
        }
        match step {
            Step::Soak { seconds, seed, keys, before } => soak = Some(Soak::new(*seconds, *seed, keys, before, &world)),
            Step::Mark(line) => say!("\u{1e}{line} {} {:016x}", world.frame, world.fingerprint()),
            Step::Play(input, keys, frames) => {
                // held from line to line if both name it, so it is not pressed again
                world.hold_only(keys);
                for _ in 0..*frames {
                    // a game that has left is not played on
                    if world.quitting {
                        break;
                    }
                    let (began, own) = (Instant::now(), crate::cost::own_ms());
                    world.step(input);
                    let own = (crate::cost::own_ms() - own) as f32;
                    if own > slowest.0 {
                        slowest = (own, world.frame);
                        world.time("step.worst", own);
                        world.time("step.worst_frame", world.frame as f32);
                    }
                    if let Some(make) = world.next.take() {
                        world = world.followed_by(make);
                        // whoever was seen in the other is not who is seen here
                        watch = Watch::default();
                        slowest = (0.0, 0);
                    }
                    if let Some(soak) = &mut soak {
                        soak.took(began.elapsed().as_secs_f32() * 1000.0, world.frame);
                    }
                    if world.quitting {
                        say!("quit frame={}", world.frame);
                    }
                    for (&(a, b), depth) in &world.clips {
                        if reported.insert((a, b)) {
                            *warned.entry("clip").or_default() += 1;
                            let (a, b) = (world.name(a), world.name(b));
                            noted.insert(named("clip", &format!("a={a} b={b}")), format!("{depth:.3}").parse().ok());
                            let told = format!("warn frame={} clip a={a} b={b} depth={depth:.3}", world.frame);
                            say!("{told}");
                            if let Some(soak) = &mut soak {
                                soak.warned("clip", told);
                            }
                        }
                    }
                    let measured: Vec<(String, f32)> = watch.moves.iter_mut().flat_map(|m| m.step(&world)).collect();
                    for (name, value) in measured {
                        world.report(&name, value);
                    }
                    let mut seen = watch.step(&world);
                    seen.extend(watch.held(&mut world));
                    for (kind, rest) in seen {
                        *warned.entry(kind).or_default() += 1;
                        // the deepest of several under one name
                        let held = noted.entry(named(kind, &rest)).or_default();
                        *held = measure(&rest).into_iter().chain(*held).reduce(f32::max);
                        let told = format!("warn frame={} kind={kind} {rest}", world.frame);
                        say!("{told}");
                        if let Some(soak) = &mut soak {
                            soak.warned(kind, told);
                        }
                    }
                }
            }
            Step::Print(None) => say!("{}", state(&world)),
            Step::Print(Some(name)) => {
                let Some(got) = value_of(&world, &cost, &warned, name) else {
                    complain!("no value named {name}");
                    return 2;
                };
                say!("value frame={} {name}={got:.3}", world.frame);
                if name == "step.worst" {
                    slowest = (0.0, 0);
                }
                // of two skins in one another, which parts, and where
                if let Some((one, other)) = name.split_once(".in.") {
                    let one = one.split('.').next().unwrap_or(one);
                    for s in world.skins_in(one, other).iter().filter(|s| s.depth > 0.005).take(16) {
                        say!("in {one}.{} {other}.{} depth={:.3} at={:.2},{:.2},{:.2}", s.part, s.into, s.depth, s.at.x, s.at.y, s.at.z);
                    }
                }
            }
            // a frame at a time, looking again after each
            Step::Until { line, name, op, value, left } => {
                let Some(got) = value_of(&world, &cost, &warned, name) else {
                    complain!("line {line}: no value named {name}");
                    return 2;
                };
                if holds(got, op, *value) {
                    expects += 1;
                    say!("until frame={} line={line} {name}={got:.3}", world.frame);
                } else if *left == 0 || world.quitting {
                    expects += 1;
                    failed += 1;
                    say!("fail frame={} line={line} expect=\"until {name} {op} {value}\" got={got:.3}", world.frame);
                } else {
                    let (line, name, op, value, left) = (*line, name.clone(), op.clone(), *value, left - 1);
                    thought.push_front(Step::Until { line, name, op, value, left });
                    thought.push_front(Step::Play(Input::default(), Vec::new(), 1));
                }
            }
            Step::Look if !pictures => say!("skipped frame={} look", world.frame),
            Step::Shot(file, ..) if !pictures => say!("skipped frame={} shot file={file}", world.frame),
            Step::Look => {
                let Some(r) = drawing(&mut renderer, 1) else { return 2 };
                look(&world, &r.capture(&world, WIDTH, HEIGHT));
            }
            Step::Stats(size) => {
                world.draw_ground();
                let Some((counts, line)) = stats(&mut as_window, &world, *size) else { return 2 };
                say!("{line}");
                cost = Some(counts);
            }
            Step::Memory((width, height)) => {
                world.draw_ground();
                // the one that `look` draws with holds every picture again, as no game does
                renderer = None;
                let Some(r) = drawing(&mut as_window, 4) else { return 2 };
                let figures = r.memory_drawn(&mut world, *width, *height);
                let told: String = figures.iter().map(|(name, mb)| format!(" {}={mb:.0}", name.trim_start_matches("memory."))).collect();
                say!("memory frame={} size={width}x{height}{told}", world.frame);
                figures.into_iter().for_each(|(name, mb)| world.time(name, mb));
            }
            Step::Bench(input, keys, frames, around) => {
                let Some(r) = drawing(&mut as_window, 4) else { return 2 };
                let Some(line) = crate::bench::word(r, &mut world, *input, keys, *frames, *around) else {
                    complain!("bench: the game has left, so there is nothing to time");
                    return 2;
                };
                say!("{line}");
                // the watchers were not looking meanwhile
                watch.jumped();
            }
            Step::Listen => listen(&mut world),
            Step::Motion(name, file, to) => {
                // asked again, from nothing
                watch.moves.retain(|m| !m.is(name));
                watch.moves.push(Moves::of(name, file.as_deref(), to.clone()));
            }
            Step::Close => {
                if !world.quitting {
                    world.close();
                    say!("quit frame={}", world.frame);
                }
            }
            Step::Put { line, name, at, turned, yaw } => {
                if !world.move_thing(name, Pose::from_parts(*at, *turned)) {
                    complain!("line {line}: nothing to move named {name}");
                    return 2;
                }
                watch.jumped();
                // the camera goes round with the player, so that `forward` is the way they face
                if name == "player" {
                    world.camera.yaw = *yaw;
                }
            }
            Step::PutBy { line, name, by, round, far } => {
                let lies = world.tumbling(by).map(|t| (t.at.translation, t.at.rotation * Vec3::Y));
                let there = lies.or_else(|| world.walker_motion(by).map(|m| (m.feet, Quat::from_rotation_y(m.facing) * Vec3::Z)));
                // or by a thing that is no walker, as one of a throng is
                let there = there.or_else(|| world.thing_pose(by).map(|p| (p.translation, p.rotation * Vec3::Z)));
                let Some((middle, ahead)) = there else {
                    complain!("line {line}: nobody named {by} to put {name} by");
                    return 2;
                };
                let way = Quat::from_rotation_y(*round) * ahead.with_y(0.0).normalize_or(Vec3::Z);
                let at = middle + way * *far;
                let at = at.with_y(world.floor_below(at + Vec3::Y * 0.7).unwrap_or(middle.y));
                let yaw = (-way.x).atan2(-way.z);
                if !world.move_thing(name, Pose::from_parts(at, Quat::from_rotation_y(yaw))) {
                    complain!("line {line}: nothing to move named {name}");
                    return 2;
                }
                watch.jumped();
                if name == "player" {
                    world.camera.yaw = yaw;
                }
            }
            Step::Hour(hour) => world.hour = Some(*hour),
            Step::Tell(name, what) => {
                world.tell(name, what);
            }
            Step::Post { name, x, z } => {
                let foot = Vec3::new(*x, world.height_at(*x, *z).unwrap_or(0.0), *z);
                world.add_post(name, foot, crate::Post::default());
            }
            Step::Cable { line, name, from, to, slack } => {
                let cable = crate::Cable::default();
                if !world.add_cable(name, from, to, crate::Cable { slack: slack.unwrap_or(cable.slack), ..cable }) {
                    complain!("line {line}: no two posts named {from} and {to}");
                    return 2;
                }
            }
            Step::Burn(name, heat) => world.set_burning(name, *heat),
            Step::Mouse(at) => world.mouse = *at,
            Step::Touch(id, at) => world.touch(*id, *at),
            Step::Drag(by) => world.drag_new += *by,
            Step::Tap(key) => {
                world.release(key);
                world.hold(key);
            }
            Step::Window(width, height) => world.resized(*width, *height),
            Step::Insets(cutout) => world.cutout = *cutout,
            Step::Clock(now) => world.clock = (*now, world.frame),
            Step::ExpectState { line, state } => {
                let got = world.fingerprint();
                expects += 1;
                if got != *state {
                    failed += 1;
                    say!("fail frame={} line={line} expect=\"state {state:016x}\" got={got:016x}", world.frame);
                }
            }
            Step::Stick(side, at) => world.sticks[*side] = *at,
            Step::Focus(has) => world.focus(*has),
            Step::Quality(settings) => settings.iter().for_each(|(name, value)| {
                world.quality.set(name, value);
            }),
            Step::Wheel(notches) => world.wheel_new += notches,
            Step::Read => {
                for (at, size, text) in world.texts() {
                    say!("text frame={} at={:.0},{:.0} size={size} {text:?}", world.frame, at.x, at.y);
                }
                for (at, size, name) in world.images() {
                    say!("image frame={} at={:.0},{:.0} size={:.0}x{:.0} {name:?}", world.frame, at.x, at.y, size.x, size.y);
                }
            }
            Step::ExpectImage { line, name, there } => {
                let found: Vec<&str> = world.images().map(|(_, _, seen)| seen).collect();
                expects += 1;
                if found.contains(&name.as_str()) != *there {
                    failed += 1;
                    let not = if *there { "" } else { "no " };
                    say!("fail frame={} line={line} expect=\"{not}image {name:?}\" got={found:?}", world.frame);
                }
            }
            Step::ExpectText { line, text, there } => {
                let found: Vec<&str> = world.texts().map(|(_, _, seen)| seen).collect();
                expects += 1;
                if found.iter().any(|seen| seen.contains(text.as_str())) != *there {
                    failed += 1;
                    let not = if *there { "" } else { "no " };
                    say!("fail frame={} line={line} expect=\"{not}text {text:?}\" got={found:?}", world.frame);
                }
            }
            Step::Shot(file, (width, height), raw) => {
                let (width, height) = (*width, *height);
                let picture = if *raw {
                    let Some(r) = drawing(&mut as_window, 4) else { return 2 };
                    r.capture_as_window(&world, width, height)
                } else {
                    let Some(r) = drawing(&mut renderer, 1) else { return 2 };
                    // the world at twice the size, for smooth edges; then the game's text and
                    // rectangles at the size saved, so that they stay sharp
                    let draws = std::mem::take(&mut world.hud.draws);
                    let frame = r.capture(&world, width * 2, height * 2);
                    world.hud.draws = draws;
                    let big = image::RgbaImage::from_raw(width * 2, height * 2, frame.rgba).expect("a whole picture");
                    let mut small = image::imageops::resize(&big, width, height, image::imageops::FilterType::Triangle);
                    r.overlay_picture(&world, &mut small);
                    small
                };
                // the folder asked for need not be there yet; if it cannot be made, saving says why
                let _ = std::path::Path::new(file).parent().map(std::fs::create_dir_all);
                match picture.save(file) {
                    Ok(()) => say!("shot frame={} file={file}", world.frame),
                    Err(e) => {
                        complain!("cannot save {file}: {e}");
                        return 2;
                    }
                }
            }
            Step::Aim { line, name, at } => {
                let at = match name {
                    Some(name) => world.middle_of(name),
                    None => Some(*at),
                };
                let Some(at) = at else {
                    complain!("line {line}: nothing to aim at named {}", name.as_deref().unwrap_or(""));
                    return 2;
                };
                world.aim_at(at);
            }
            Step::Camera { line, eye } => {
                if let Some(Eye::At(name, ..)) = eye
                    && world.middle_of(name).is_none()
                {
                    complain!("line {line}: nothing to look at named {name}");
                    return 2;
                }
                world.eye = eye.clone();
            }
            Step::Expect { line, name, op, value } => {
                let found = value_of(&world, &cost, &warned, name);
                let Some(got) = found else {
                    complain!("line {line}: no value named {name}");
                    return 2;
                };
                expects += 1;
                if !holds(got, op, *value) {
                    failed += 1;
                    let when = if name == "step.worst" { format!(" step={}", slowest.1) } else { String::new() };
                    say!("fail frame={} line={line} expect=\"{name} {op} {value}\" got={got:.3}{when}", world.frame);
                }
                if name == "step.worst" {
                    slowest = (0.0, 0);
                }
            }
        }
    }
    // a slide, a snap or a foot in the ground is measured at its worst, not as it was first told
    for ((kind, a), worst) in &watch.worst {
        let worst = if *kind == "snap" { worst.round() } else { (worst * 100.0).round() / 100.0 };
        noted.insert(named(kind, &format!("a={a}")), Some(worst));
    }
    // the game's own mistakes, told as they were made, fail the run too
    let mistakes = world.mistakes.len();
    let errors = if mistakes > 0 { format!(" errors={mistakes}") } else { String::new() };
    say!(
        "done frames={} expects={expects} failed={failed} warnings={} state={:016x}{errors}",
        world.frame,
        warned.values().sum::<u32>(),
        world.fingerprint()
    );
    i32::from(failed > 0 || mistakes > 0)
}

/// What `expect`, `print` and `wait until` read: what the last `stats` found, the warnings so far,
/// or a value of the world.
fn value_of(world: &World, cost: &Option<Stats>, warned: &BTreeMap<&str, u32>, name: &str) -> Option<f32> {
    match (name, cost) {
        ("triangles", Some(c)) => Some(c.triangles as f32),
        ("draws", Some(c)) => Some(c.draws as f32),
        ("warnings", _) => Some(warned.values().sum::<u32>() as f32),
        (
            "warnings.clip" | "warnings.through" | "warnings.stuck" | "warnings.posed" | "warnings.upright"
            | "warnings.run_through" | "warnings.body" | "warnings.pop" | "warnings.float" | "warnings.waded"
            | "warnings.trapped" | "warnings.fell" | "warnings.slide" | "warnings.snap" | "warnings.sunk"
            | "warnings.held" | "warnings.wall" | "warnings.doorway",
            _,
        ) => Some(warned.get(&name[9..]).copied().unwrap_or(0) as f32),
        _ => world.value(name),
    }
}

fn holds(got: f32, op: &str, value: f32) -> bool {
    match op {
        "==" => (got - value).abs() < 0.001,
        "!=" => (got - value).abs() >= 0.001,
        "<" => got < value,
        "<=" => got <= value,
        ">" => got > value,
        _ => got >= value,
    }
}

/// The renderer for pictures, made when first asked for; none, said why, with nothing to draw
/// with.
fn drawing(slot: &mut Option<Renderer>, samples: u32) -> Option<&mut Renderer> {
    if slot.is_none() {
        match Renderer::try_offscreen(samples) {
            Ok(made) => {
                if let Some(name) = &made.software {
                    say!("note: drawing in software, with {name}, not a graphics card");
                }
                *slot = Some(made);
            }
            Err(e) => complain!("{e}: `look`, `shot` and `stats` need one"),
        }
    }
    slot.as_mut()
}

/// What `stats` says: the counts and the time of a frame as the window draws it, by what the
/// world asks for, one frame after another with no screen to wait for.
fn stats(slot: &mut Option<Renderer>, world: &World, (width, height): (u32, u32)) -> Option<(Stats, String)> {
    let r = drawing(slot, 4)?;
    let (counts, ms, parts) = r.measure_passes(world, width, height, 30);
    let parts: String = parts.iter().map(|(name, ms)| format!(" {name}_ms={ms:.2}")).collect();
    let software = if r.software.is_some() { " software=true" } else { "" };
    let line = format!(
        "stats frame={} draws={} instances={} triangles={} shadow_triangles={} ms={ms:.2} size={width}x{height} samples={}{parts}{software}",
        world.frame, counts.draws, counts.instances, counts.triangles, counts.shadow_triangles, r.samples,
    );
    Some((counts, line))
}

/// The line `print` gives: the player, the clips and what the game reports.
pub(crate) fn state(world: &World) -> String {
    let player = ["x", "y", "z", "grounded", "clips"].into_iter().filter_map(|n| Some((n, world.value(n)?)));
    let values: String = player.chain(world.reported()).map(|(n, v)| format!(" {n}={v:.3}")).collect();
    format!("state frame={}{values}", world.frame)
}

/// Say what was played since the last `listen`, and which loops can be heard now.
fn listen(world: &mut World) {
    let line = |kind: &str, frame: u64, name: &str, distance: f32, volume: f32, pan: f32| {
        // adding zero turns -0.00 into 0.00
        say!("{kind} frame={frame} name={name} distance={distance:.1} volume={volume:.2} pan={:.2}", pan + 0.0);
    };
    for h in std::mem::take(&mut world.sounds.new) {
        line("hear", h.frame, &h.name, h.distance, h.volume, h.pan);
    }
    for (name, distance, volume, pan) in world.loops_heard().filter(|l| l.2 > 0.0) {
        line("loop", world.frame, name, distance, volume, pan);
    }
    if let Some(piece) = &world.sounds.around.piece {
        line("music", world.frame, &piece.sound, 0.0, world.music_volume(), 0.0);
    }
}

/// Say in words what is on the screen.
fn look(world: &World, frame: &Frame) {
    let eye = world.camera().0;
    let view = crate::render::view_of(world, WIDTH as f32 / HEIGHT as f32);
    // one pass over the picture: pixel count and box for each id
    let ids = world.things.len() + world.batches.len() + 2;
    let mut seen = vec![(0u32, WIDTH, HEIGHT, 0, 0); ids];
    for (at, &id) in frame.ids.iter().enumerate() {
        let (x, y) = (at as u32 % WIDTH, at as u32 / WIDTH);
        let s = &mut seen[id as usize];
        *s = (s.0 + 1, s.1.min(x), s.2.min(y), s.3.max(x), s.4.max(y));
    }
    let share = |pixels: u32| 100.0 * pixels as f32 / (WIDTH * HEIGHT) as f32;
    for (index, thing) in world.things.iter().enumerate() {
        let (pixels, left, top, right, bottom) = seen[index + 1];
        let model = model_of(world, index);
        let name = &thing.name;
        if pixels > 0 {
            say!(
                "see frame={} name={name} screen={left},{top} size={}x{} share={:.1}% distance={:.1}",
                world.frame,
                right - left + 1,
                bottom - top + 1,
                share(pixels),
                eye.distance(model.w_axis.truncate()),
            );
        } else {
            // every corner behind, or every corner past the same edge; otherwise something is in front
            let corners: Vec<Vec4> = world.meshes[thing.mesh]
                .vertices
                .iter()
                .map(|v| view * model * Vec3::from_array(v.pos).extend(1.0))
                .collect();
            let all = |out: fn(&Vec4) -> bool| corners.iter().all(out);
            let why = if world.hides(index) {
                "in_fog"
            } else if all(|c| c.w <= 0.0) {
                "behind_camera"
            } else if all(|c| c.x > c.w) || all(|c| c.x < -c.w) || all(|c| c.y > c.w) || all(|c| c.y < -c.w) {
                "off_screen"
            } else {
                "covered"
            };
            say!("see frame={} name={name} share=0% why={why}", world.frame);
        }
    }
    // scenery is too much to list one by one: one line for each kind that shows
    let mut kinds = std::collections::BTreeMap::new();
    for (index, batch) in world.batches.iter().enumerate() {
        *kinds.entry(batch.name.as_str()).or_insert(0) += seen[world.things.len() + 1 + index].0;
    }
    kinds.insert("grass", seen[ids - 1].0);
    for (name, pixels) in kinds.into_iter().filter(|&(_, pixels)| pixels > 0) {
        say!("see frame={} name={name} share={:.1}%", world.frame, share(pixels));
    }
}
