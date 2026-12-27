//! Buttons, toggles and sliders for menus, said again each step as all that is drawn is, and worked by
//! the pointer or, while the pointer is free, by a pad or the arrow keys. There is no layout: a game
//! says where each one goes.

use rapier3d::glamx::Vec2;

use crate::World;

const BACK: [f32; 4] = [0.08, 0.08, 0.11, 0.85];
const LIT: [f32; 4] = [1.0, 0.7, 0.3, 1.0];
const OFF: [f32; 4] = [0.35, 0.35, 0.4, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

#[derive(Default)]
pub(crate) struct Widgets {
    /// The one a pad works, by its place in the order they are drawn.
    picked: usize,
    /// How many have been drawn since the last step.
    drawn: usize,
    /// The slider the pointer is dragging.
    dragged: Option<usize>,
    /// Where the pointer was at the last step, and whether it has moved since.
    pointer: Option<Vec2>,
    moved: bool,
    /// Which way the left stick is pushed across and up, and which of the two it was pushed this step.
    stick: [i8; 2],
    pushed: [i8; 2],
}

impl World {
    /// A step has begun: the pick goes up or down among those drawn at the last one.
    pub(crate) fn turn_widgets(&mut self) {
        let stick = self.left_stick().to_array().map(|v| if v.abs() > 0.5 { v.signum() as i8 } else { 0 });
        let held = self.held("MouseLeft");
        let widgets = &mut self.widgets;
        // a push counts once, as it begins
        widgets.pushed = [0, 1].map(|i| if stick[i] == widgets.stick[i] { 0 } else { stick[i] });
        widgets.stick = stick;
        widgets.moved = widgets.pointer != self.mouse;
        widgets.pointer = self.mouse;
        let (count, pushed) = (std::mem::take(&mut widgets.drawn), widgets.pushed[1]);
        if !held || count == 0 {
            widgets.dragged = None;
        }
        // with none on screen, or no menu open, the next menu starts at its first
        if count == 0 || !self.free_mouse {
            self.widgets.picked = 0;
            return;
        }
        let down = self.pressed("PadDPadDown") || self.pressed("ArrowDown") || pushed < 0;
        let up = self.pressed("PadDPadUp") || self.pressed("ArrowUp") || pushed > 0;
        let by = down as usize + if up { count - 1 } else { 0 };
        self.widgets.picked = (self.widgets.picked + by) % count;
    }

    /// The box of the next widget: its place among them, whether it was clicked, and whether a pad
    /// or `Enter` works it now.
    fn widget(&mut self, at: Vec2, size: Vec2) -> (usize, bool, bool) {
        let index = self.widgets.drawn;
        self.widgets.drawn += 1;
        let over = self.mouse.is_some_and(|m| m.cmpge(at).all() && m.cmplt(at + size).all());
        let clicked = over && self.pressed("MouseLeft");
        // a pointer left lying on one does not take the pick back from the pad
        if clicked || over && self.widgets.moved {
            self.widgets.picked = index;
        }
        let picked = self.free_mouse && self.widgets.picked == index;
        self.draw_round_rect(at, size, 8.0, BACK);
        let lit = if self.free_mouse { picked } else { over };
        if lit {
            self.draw_border(at, size, 8.0, 3.0, LIT);
        }
        (index, clicked, picked)
    }

    /// Whether the widget was chosen. The press that chose it is spent: it is not held in the steps
    /// that follow, so that who closes a menu with a pad does not jump.
    fn chosen(&mut self, clicked: bool, picked: bool) -> bool {
        let chosen = clicked || picked && (self.pressed("PadSouth") || self.pressed("Enter"));
        if chosen {
            for key in ["MouseLeft", "PadSouth", "Enter"] {
                if let Some(key) = self.keys_down.take(key) {
                    self.keys_dropped.insert(key);
                }
            }
        }
        chosen
    }

    fn label(&mut self, label: &str, at: Vec2, size: Vec2) {
        let em = size.y * 0.5;
        let y = (size.y - self.text_size(label, em).y) * 0.5;
        self.draw_text(label, at + Vec2::new(size.y * 0.35, y), em, WHITE);
    }

    /// A button for this step, its left top corner at `at`: true on the step it is chosen, by a
    /// click or a tap, or by `PadSouth` or `Enter` while the pointer is free and the button picked.
    /// While `free_mouse` is true the d-pad, the left stick and the up and down arrows move the pick
    /// among the widgets, in the order they are drawn.
    pub fn button(&mut self, label: &str, at: Vec2, size: Vec2) -> bool {
        let (_, clicked, picked) = self.widget(at, size);
        let em = size.y * 0.5;
        let middle = at + (size - self.text_size(label, em)) * 0.5;
        self.draw_text(label, middle, em, WHITE);
        self.chosen(clicked, picked)
    }

    /// A switch with its name, worked as a `button` is: choosing it turns `on` round, and it is
    /// true on the step that happens.
    pub fn toggle(&mut self, label: &str, on: &mut bool, at: Vec2, size: Vec2) -> bool {
        let (_, clicked, picked) = self.widget(at, size);
        let chosen = self.chosen(clicked, picked);
        *on ^= chosen;
        self.label(label, at, size);
        let track = Vec2::new(size.y * 1.2, size.y * 0.6);
        let left = at + Vec2::new(size.x - track.x - size.y * 0.35, (size.y - track.y) * 0.5);
        self.draw_round_rect(left, track, track.y * 0.5, if *on { LIT } else { OFF });
        let knob = Vec2::splat(track.y - 6.0);
        let along = if *on { track.x - knob.x - 3.0 } else { 3.0 };
        self.draw_round_rect(left + Vec2::new(along, 3.0), knob, knob.y * 0.5, WHITE);
        chosen
    }

    /// A slider with its name, `value` from 0 to 1: true on each step it is changed. The pointer
    /// presses on its track and drags; while the pointer is free and the slider picked, left and
    /// right on the d-pad, the left stick or the arrows move it by a tenth.
    pub fn slider(&mut self, label: &str, value: &mut f32, at: Vec2, size: Vec2) -> bool {
        let before = *value;
        let (index, clicked, picked) = self.widget(at, size);
        let long = size.x * 0.45;
        let left = at.x + size.x - long - size.y * 0.35;
        if let Some(mouse) = self.mouse {
            // on the track or just short of it; on the name it only picks
            if clicked && mouse.x >= left - size.y * 0.25 {
                self.widgets.dragged = Some(index);
            }
            if self.widgets.dragged == Some(index) {
                *value = ((mouse.x - left) / long).clamp(0.0, 1.0);
            }
        }
        if picked {
            let right = self.pressed("PadDPadRight") || self.pressed("ArrowRight") || self.widgets.pushed[0] > 0;
            let back = self.pressed("PadDPadLeft") || self.pressed("ArrowLeft") || self.widgets.pushed[0] < 0;
            if right != back {
                *value = (*value + if right { 0.1 } else { -0.1 }).clamp(0.0, 1.0);
            }
        }
        self.label(label, at, size);
        let middle = at.y + size.y * 0.5;
        let filled = long * value.clamp(0.0, 1.0);
        self.draw_round_rect(Vec2::new(left, middle - 3.0), Vec2::new(long, 6.0), 3.0, OFF);
        self.draw_round_rect(Vec2::new(left, middle - 3.0), Vec2::new(filled, 6.0), 3.0, LIT);
        let knob = size.y * 0.4;
        self.draw_round_rect(Vec2::new(left + filled - knob * 0.5, middle - knob * 0.5), Vec2::splat(knob), knob * 0.5, WHITE);
        *value != before
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Vec2, Vec3};

    use crate::{Terrain, World, run_script};

    fn menu() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let (mut open, mut music, mut level) = (false, false, 0.5);
        world.on_step(move |w| {
            if w.pressed("PadStart") {
                open = !open;
                (w.free_mouse, w.paused) = (open, open);
            }
            if open {
                let size = Vec2::new(400.0, 48.0);
                let at = |i: f32| Vec2::new(440.0, 200.0 + 60.0 * i);
                if w.button("Resume", at(0.0), size) {
                    open = false;
                    (w.free_mouse, w.paused) = (false, false);
                }
                w.toggle("Music", &mut music, at(1.0), size);
                w.slider("Volume", &mut level, at(2.0), size);
                if w.button("Quit", at(3.0), size) {
                    w.quit();
                }
            }
            w.report("music", music as u8 as f32);
            w.report("level", level);
        });
        world
    }

    #[test]
    fn widgets_are_worked_by_the_pointer_and_by_a_pad() {
        // a pad: it starts on the first, and the press that resumes is not then a jump
        let pad = "wait 30\nexpect no text \"Resume\"\nPadStart 1\nexpect text \"Resume\"\nPadSouth 10\n\
                   expect no text \"Resume\"\nexpect paused false\nexpect grounded true\nwait 1\n\
                   PadStart 1\nPadDPadDown 1\nPadSouth 1\nexpect music 1\nwait 1\n\
                   PadDPadDown 1\nPadDPadRight 1\nexpect level 0.6\nstick left -1 0\nwait 30\nexpect level 0.5\n\
                   stick left 0 0\nwait 1\nstick left 0 -1\nwait 30\nstick left 0 0\nPadSouth 1\nexpect quit true";
        assert_eq!(run_script(menu(), pad), 0);
        // the pointer: a click, a drag along the slider and past both ends, and a click on its name
        let pointer = "PadStart 1\nmouse 640 284\nMouseLeft 1\nexpect music 1\nwait 1\n\
                       mouse 733 344\nMouseLeft 1\nexpect level 0.499\nmouse 1200 500\nMouseLeft 1\nexpect level 1\n\
                       mouse 0 0\nMouseLeft 1\nexpect level 0\nwait 1\nmouse 480 344\nMouseLeft 1\nexpect level 0\n\
                       wait 1\nmouse 640 404\nwait 1\nexpect quit false\nMouseLeft 1\nexpect quit true";
        assert_eq!(run_script(menu(), pointer), 0);
        // the pointer picks as it moves, and lying still leaves the pick to the keys
        let both = "PadStart 1\nmouse 640 404\nwait 1\nArrowUp 1\nArrowRight 1\nexpect level 0.6\nwait 1\n\
                    ArrowUp 1\nEnter 1\nexpect music 1\nexpect quit false";
        assert_eq!(run_script(menu(), both), 0);
    }
}
