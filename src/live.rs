//! `--live`: the world held open and played a few script lines at a time, which is what
//! `wayfire mcp` (in `cli/`) drives. Each line of stdin is `{"script": "..."}`. What the script
//! says goes to stdout as ever. A line that starts with U+001E is for the driver: first
//! `ready {about the game}`, then `LINE FRAME STATE` after each script line that does something,
//! with line 0 once all that was sent has been played.

use std::collections::VecDeque;
use std::io::{BufRead, Lines, StdinLock};

use crate::World;
use crate::front::{Front, logo};
use crate::script::{Step, parse, play};

pub(crate) fn run(front: &Front, world: World) -> i32 {
    let about = serde_json::json!({
        "engine": env!("CARGO_MANIFEST_DIR"),
        "title": front.title,
        "default_title": front.title == Front::default().title,
        "default_icon": (front.icon)(64) == logo(64),
    });
    println!("\u{1e}ready {about}");
    // the first mark says where the world starts
    play(world, Live { queue: [Step::Mark(0)].into(), sent: std::io::stdin().lock().lines() })
}

/// The steps of each thing sent, as they come; the end of stdin ends the game.
struct Live {
    queue: VecDeque<Step>,
    sent: Lines<StdinLock<'static>>,
}

impl Iterator for Live {
    type Item = Step;

    fn next(&mut self) -> Option<Step> {
        while self.queue.is_empty() {
            let line = self.sent.next()?.ok()?;
            let sent: serde_json::Value = serde_json::from_str(&line).ok()?;
            self.queue = steps(sent["script"].as_str()?);
        }
        self.queue.pop_front()
    }
}

/// The steps of a script with a mark after each line; none but the last mark if a line of it
/// cannot be read, so that what is sent is played whole or not at all.
fn steps(script: &str) -> VecDeque<Step> {
    let mut steps = VecDeque::new();
    if let Err(e) = parse(script) {
        println!("refused: {e}");
    } else {
        for (number, line) in script.lines().enumerate() {
            // behind as many empty lines as came before it, so that what it says names its line
            let of_line = parse(&format!("{}{line}", "\n".repeat(number))).expect("read a moment ago");
            if !of_line.is_empty() {
                steps.extend(of_line);
                steps.push_back(Step::Mark(number + 1));
            }
        }
    }
    steps.push_back(Step::Mark(0));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_has_a_mark_and_a_bad_one_refuses_all() {
        let marks = |script: &str| {
            steps(script).iter().filter_map(|s| if let Step::Mark(line) = s { Some(*line) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(marks("\u{feff}wait 1\n# a note\n\nwheel -1\nexpect clips 0"), [1, 4, 5, 0]);
        assert_eq!(marks("wait 1\nfly 3"), [0]);
    }
}
