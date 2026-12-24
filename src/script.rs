//! Play a game from a text file and answer in text.

use rapier3d::glamx::{Vec3, Vec4};

use crate::render::{Frame, Renderer, model_of, projection};
use crate::window::with_pad;
use crate::{Input, World};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

enum Step {
    /// The keys and buttons held by name, for that many frames.
    Play(Input, Vec<String>, u32),
    Print,
    Look,
    Stats,
    Listen,
    Shot(String, (u32, u32)),
    Expect { line: usize, name: String, op: String, value: f32 },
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

fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    // PowerShell and Notepad may start a file with a byte-order mark
    for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line_number = number + 1;
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        let bad = || format!("line {line_number}: cannot read \"{}\"", line.trim());
        let step = match words.as_slice() {
            [] => continue,
            ["print"] => Step::Print,
            ["look"] => Step::Look,
            ["stats"] => Step::Stats,
            ["listen"] => Step::Listen,
            ["shot", file] => Step::Shot(file.to_string(), (WIDTH, HEIGHT)),
            ["shot", file, size] => Step::Shot(file.to_string(), picture_size(size).ok_or_else(bad)?),
            ["turn", degrees] => {
                let turn = degrees.parse::<f32>().map_err(|_| bad())?.to_radians();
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
    use rapier3d::glamx::Vec3;

    use crate::{Terrain, World};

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
    fn scripts_are_read_or_refused_whole() {
        let steps = super::parse("expect grounded true\nexpect z > 1 # note\nforward+run 3\nturn 90").unwrap();
        assert_eq!(steps.len(), 4);
        assert_eq!(super::parse("\u{feff}wait 1").unwrap().len(), 1);
        assert!(super::parse("wait 1\nfly 3").is_err());
        assert!(super::parse("expect z ~ 1").is_err());
        assert!(super::parse("listen\nexpect heard.knock > 0\nexpect loop.wind >= 0.1").is_ok());
        assert!(super::parse("shot a.png 1280x720").is_ok());
        assert!(super::parse("forward+KeyE+Digit1+F12+Space+MouseLeft+PadDPadUp 3").is_ok());
        for wrong in ["KeyEE 1", "Keye 1", "F25 1", "PadA 1", "Shift 1"] {
            assert!(super::parse(wrong).is_err(), "{wrong}");
        }
        assert!(super::parse("shot a.png 1280").is_err() && super::parse("shot a.png 0x720").is_err());
    }
}

/// Returns the exit code: 0 all expects held, 1 one did not, 2 the script cannot be run.
pub fn run_script(mut world: World, text: &str) -> i32 {
    let steps = match parse(text) {
        Ok(steps) => steps,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    // Only pictures need the graphics card, so a physics-only script stays small.
    let mut renderer: Option<Renderer> = None;
    let (mut expects, mut failed, mut warned) = (0, 0, 0);
    let mut reported = std::collections::BTreeSet::new();
    let mut cost = None;
    for step in &steps {
        match step {
            Step::Play(input, keys, frames) => {
                // held from line to line if both name it, so it is not pressed again
                world.hold_only(keys);
                // a pad's buttons ask of the player what a real pad's do
                let input = with_pad(*input, |_| 0.0, |b| world.keys_down.contains(&format!("Pad{b:?}")));
                for _ in 0..*frames {
                    world.step(&input);
                    for (&(a, b), depth) in &world.clips {
                        if reported.insert((a, b)) {
                            warned += 1;
                            let (a, b) = (world.name(a), world.name(b));
                            println!("warn frame={} clip a={a} b={b} depth={depth:.3}", world.frame);
                        }
                    }
                }
            }
            Step::Print => {
                print!("state frame={}", world.frame);
                for name in ["x", "y", "z", "grounded", "clips"] {
                    if let Some(v) = world.value(name) {
                        print!(" {name}={v:.3}");
                    }
                }
                println!();
            }
            Step::Look => {
                let r = renderer.get_or_insert_with(Renderer::offscreen);
                look(&world, &r.capture(&world, WIDTH, HEIGHT));
            }
            Step::Stats => {
                let r = renderer.get_or_insert_with(Renderer::offscreen);
                let (stats, ms) = r.measure(&world, 1280, 720, 30);
                println!(
                    "stats frame={} draws={} instances={} triangles={} shadow_triangles={} ms={ms:.1} size=1280x720",
                    world.frame, stats.draws, stats.instances, stats.triangles, stats.shadow_triangles,
                );
                cost = Some(stats);
            }
            Step::Listen => listen(&mut world),
            Step::Shot(file, (width, height)) => {
                let (width, height) = (*width, *height);
                let r = renderer.get_or_insert_with(Renderer::offscreen);
                let frame = r.capture(&world, width * 2, height * 2);
                let big = image::RgbaImage::from_raw(width * 2, height * 2, frame.rgba).expect("a whole picture");
                let small = image::imageops::resize(&big, width, height, image::imageops::FilterType::Triangle);
                match small.save(file) {
                    Ok(()) => println!("shot frame={} file={file}", world.frame),
                    Err(e) => {
                        eprintln!("cannot save {file}: {e}");
                        return 2;
                    }
                }
            }
            Step::Expect { line, name, op, value } => {
                // what the last `stats` found can be expected too
                let found = match (name.as_str(), &cost) {
                    ("triangles", Some(c)) => Some(c.triangles as f32),
                    ("draws", Some(c)) => Some(c.draws as f32),
                    _ => world.value(name),
                };
                let Some(got) = found else {
                    eprintln!("line {line}: no value named {name}");
                    return 2;
                };
                let held = match op.as_str() {
                    "==" => (got - value).abs() < 0.001,
                    "!=" => (got - value).abs() >= 0.001,
                    "<" => got < *value,
                    "<=" => got <= *value,
                    ">" => got > *value,
                    _ => got >= *value,
                };
                expects += 1;
                if !held {
                    failed += 1;
                    println!("fail frame={} line={line} expect=\"{name} {op} {value}\" got={got:.3}", world.frame);
                }
            }
        }
    }
    println!(
        "done frames={} expects={expects} failed={failed} warnings={warned} state={:016x}",
        world.frame,
        world.fingerprint()
    );
    i32::from(failed > 0)
}

/// Say what was played since the last `listen`, and which loops can be heard now.
fn listen(world: &mut World) {
    let line = |kind: &str, frame: u64, name: &str, distance: f32, volume: f32, pan: f32| {
        // adding zero turns -0.00 into 0.00
        println!("{kind} frame={frame} name={name} distance={distance:.1} volume={volume:.2} pan={:.2}", pan + 0.0);
    };
    for h in std::mem::take(&mut world.sounds.new) {
        line("hear", h.frame, &h.name, h.distance, h.volume, h.pan);
    }
    for (name, &(at, volume)) in &world.sounds.loops {
        let (distance, volume, pan) = world.hearing(at, volume);
        if volume > 0.0 {
            line("loop", world.frame, name, distance, volume, pan);
        }
    }
}

/// Say in words what is on the screen.
fn look(world: &World, frame: &Frame) {
    let (eye, target) = world.camera();
    let view = projection(eye, target, WIDTH as f32 / HEIGHT as f32);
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
            println!(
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
            let why = if all(|c| c.w <= 0.0) {
                "behind_camera"
            } else if all(|c| c.x > c.w) || all(|c| c.x < -c.w) || all(|c| c.y > c.w) || all(|c| c.y < -c.w) {
                "off_screen"
            } else {
                "covered"
            };
            println!("see frame={} name={name} share=0% why={why}", world.frame);
        }
    }
    // scenery is too much to list one by one: one line for each kind that shows
    let mut kinds = std::collections::BTreeMap::new();
    for (index, batch) in world.batches.iter().enumerate() {
        *kinds.entry(batch.name.as_str()).or_insert(0) += seen[world.things.len() + 1 + index].0;
    }
    kinds.insert("grass", seen[ids - 1].0);
    for (name, pixels) in kinds.into_iter().filter(|&(_, pixels)| pixels > 0) {
        println!("see frame={} name={name} share={:.1}%", world.frame, share(pixels));
    }
}
