//! What a controller means, without hardware and without waiting.

use std::time::Duration;

use ss_controller::pad::{DEAD_ZONE, FIRST_REPEAT, NEXT_REPEAT, TRIGGER_DOWN};
use ss_controller::{Button, Buttons, Direction, Input, Listening, Pad, PadState, Shortcut};

const STEP: Duration = Duration::from_millis(33);

fn buttons(names: &str) -> Buttons {
    Buttons::from_names(names.split_whitespace()).expect("known names")
}

/// "A LT D-Up": the triggers become axes.
fn held(names: &str) -> PadState {
    let all = buttons(names);
    let trigger = |button| if all.has(button) { 255 } else { 0 };
    PadState {
        buttons: all.without(buttons("LT RT")),
        left_trigger: trigger(Button::Lt),
        right_trigger: trigger(Button::Rt),
        stick: (0, 0),
    }
}

fn stick(x: i16, y: i16) -> PadState {
    PadState {
        stick: (x, y),
        ..PadState::default()
    }
}

struct Try {
    pad: Pad,
    now: Duration,
    listening: Listening,
}

impl Try {
    fn new(in_front: bool, shortcuts: &[(&str, bool)]) -> Self {
        let mut new = Self {
            pad: Pad::default(),
            now: Duration::ZERO,
            listening: Listening {
                in_front,
                shortcuts: shortcuts
                    .iter()
                    .enumerate()
                    .map(|(id, (names, in_background))| Shortcut {
                        id,
                        buttons: buttons(names),
                        in_background: *in_background,
                    })
                    .collect(),
            },
        };
        new.read(PadState::default());
        new
    }

    /// Without the `Down` reports, which have a test of their own.
    fn read(&mut self, state: PadState) -> Vec<Input> {
        self.now += STEP;
        let mut out = self.pad.read(state, self.now, &self.listening);
        out.retain(|input| !matches!(input, Input::Down(_)));
        out
    }

    fn hold(&mut self, names: &str) -> Vec<Input> {
        self.read(held(names))
    }

    /// Keeps `state` for `time` and counts the moves.
    fn moves_in(&mut self, state: PadState, time: Duration) -> usize {
        let end = self.now + time;
        let mut moves = 0;
        while self.now < end {
            moves += self.read(state).len();
        }
        moves
    }
}

fn go(to: Direction) -> Input {
    Input::Move { to, repeat: false }
}

#[test]
fn a_button_held_down_is_one_press() {
    let mut pad = Try::new(true, &[]);
    assert_eq!(pad.hold("A"), [Input::Press(Button::A)]);
    for _ in 0..100 {
        assert_eq!(pad.hold("A"), []);
    }
    assert_eq!(pad.hold(""), []);
    assert_eq!(pad.hold("A"), [Input::Press(Button::A)]);
}

#[test]
fn every_button_has_its_3x_name() {
    for button in Button::ALL {
        assert_eq!(Button::from_name(button.name()), Some(button));
    }
    assert_eq!(Buttons::from_names(["A", "Turbo"]), None);
    assert_eq!(buttons("LB A").names(), ["A", "LB"]);
}

/// 3.x repeated only the stick; the arrows moved one row per press, so a
/// long list needed one press for each row.
#[test]
fn differs_from_3x_the_arrows_repeat_as_the_stick() {
    for state in [held("D-Down"), stick(0, -20_000)] {
        let mut pad = Try::new(true, &[]);
        assert_eq!(pad.read(state), [go(Direction::Down)]);
        let almost = FIRST_REPEAT.saturating_sub(3 * STEP);
        assert_eq!(pad.moves_in(state, almost), 0);
        let second = Duration::from_secs(1);
        let moves = pad.moves_in(state, second + 3 * STEP);
        let expected = second.as_millis() / NEXT_REPEAT.as_millis();
        // Rounded up to the next reading each time.
        assert!((6..=expected as usize + 1).contains(&moves), "{moves}");
        assert_eq!(pad.read(PadState::default()), []);
        assert_eq!(pad.moves_in(PadState::default(), second), 0);
    }
}

#[test]
fn the_stick_has_a_dead_zone_and_four_directions() {
    let mut pad = Try::new(true, &[]);
    assert_eq!(pad.read(stick(DEAD_ZONE, -DEAD_ZONE)), []);
    assert_eq!(pad.read(stick(0, DEAD_ZONE + 1)), [go(Direction::Up)]);
    // A finger that trembles at the edge does not move again.
    assert_eq!(pad.read(stick(0, DEAD_ZONE - 500)), []);
    assert_eq!(pad.read(stick(0, DEAD_ZONE + 1)), []);
    // A diagonal keeps the direction it had.
    assert_eq!(pad.read(stick(12_000, 11_000)), []);
    assert_eq!(pad.read(stick(20_000, 5_000)), [go(Direction::Right)]);
    assert_eq!(pad.read(stick(0, 0)), []);
    assert_eq!(pad.read(stick(-30_000, 0)), [go(Direction::Left)]);
    assert_eq!(pad.read(stick(0, i16::MIN)), [go(Direction::Down)]);
}

#[test]
fn a_trigger_is_a_button_above_half() {
    let mut pad = Try::new(true, &[]);
    let pull = |value| PadState {
        left_trigger: value,
        ..PadState::default()
    };
    assert_eq!(pad.read(pull(TRIGGER_DOWN)), []);
    assert_eq!(pad.read(pull(TRIGGER_DOWN + 1)), [Input::LtHeld(true)]);
    assert_eq!(pad.read(pull(TRIGGER_DOWN - 5)), []);
    assert_eq!(pad.read(pull(20)), [Input::LtHeld(false)]);
}

#[test]
fn both_triggers_end_the_hold_of_lt() {
    let mut pad = Try::new(true, &[]);
    assert_eq!(pad.hold("LT"), [Input::LtHeld(true)]);
    assert_eq!(
        pad.hold("LT RT"),
        [Input::LtHeld(false), Input::BothTriggers]
    );
    assert_eq!(pad.hold("LT RT"), []);
    assert_eq!(pad.hold("LT"), []);
    assert_eq!(pad.hold(""), []);
    // RT first, or alone.
    assert_eq!(pad.hold("RT"), []);
    assert_eq!(pad.hold("RT LT"), [Input::BothTriggers]);
}

#[test]
fn a_shortcut_needs_exactly_its_buttons() {
    let mut pad = Try::new(true, &[("LB A", false)]);
    assert_eq!(pad.hold("LB A"), [Input::Shortcut(0)]);
    assert_eq!(pad.hold("LB A"), []);
    pad.hold("");
    assert_eq!(pad.hold("X"), [Input::Press(Button::X)]);
    assert_eq!(pad.hold("X LB"), [Input::Press(Button::Lb)]);
    assert_eq!(pad.hold("X LB A"), [Input::Press(Button::A)]);
}

/// In 3.x the first button of a shortcut also did its own action: LB+A
/// moved the list one page up, then ran the shortcut.
#[test]
fn differs_from_3x_the_first_button_of_a_shortcut_waits() {
    let mut pad = Try::new(true, &[("LB A", false)]);
    assert_eq!(pad.hold("LB"), []);
    assert_eq!(pad.hold("LB A"), [Input::Shortcut(0)]);
    // Until everything is released, nothing else.
    assert_eq!(pad.hold("LB"), []);
    assert_eq!(pad.hold("LB X"), []);
    assert_eq!(pad.hold(""), []);
    // Alone it still does its own action, when it is released.
    assert_eq!(pad.hold("LB"), []);
    assert_eq!(pad.hold(""), [Input::Press(Button::Lb)]);
    // With another button the two are separate presses again.
    assert_eq!(pad.hold("LB"), []);
    assert_eq!(
        pad.hold("LB X"),
        [Input::Press(Button::Lb), Input::Press(Button::X)]
    );
}

#[test]
fn a_shortcut_inside_a_longer_one_waits_for_the_release() {
    let mut pad = Try::new(true, &[("LB A", false), ("LB A Y", false)]);
    pad.hold("LB");
    assert_eq!(pad.hold("LB A"), []);
    assert_eq!(pad.hold("LB A Y"), [Input::Shortcut(1)]);
    pad.hold("");
    pad.hold("LB");
    assert_eq!(pad.hold("LB A"), []);
    assert_eq!(pad.hold("LB"), [Input::Shortcut(0)]);
    assert_eq!(pad.hold("LB A"), []);
}

#[test]
fn an_arrow_of_a_shortcut_does_not_move_the_list() {
    let mut pad = Try::new(true, &[("LB D-Up", false)]);
    pad.hold("LB");
    assert_eq!(pad.hold("LB D-Up"), [Input::Shortcut(0)]);
    assert_eq!(pad.moves_in(held("LB D-Up"), Duration::from_secs(2)), 0);
}

#[test]
fn behind_another_program_only_marked_shortcuts_count() {
    let mut pad = Try::new(false, &[("LB A", false), ("LB Y", true)]);
    for names in ["A", "B", "Start", "LT", "LT RT", "D-Down", "LB A"] {
        assert_eq!(pad.hold(names), [], "{names}");
        assert_eq!(pad.hold(""), [], "{names} released");
    }
    assert_eq!(pad.moves_in(stick(0, 32_000), Duration::from_secs(1)), 0);
    assert_eq!(pad.hold("LB Y"), [Input::Shortcut(1)]);
}

#[test]
fn what_was_down_before_does_not_count() {
    let mut pad = Try::new(true, &[]);
    pad.hold("A LT D-Down");
    // The window went away and came back with the buttons still down.
    pad.pad.start_over();
    let mut state = held("A LT D-Down");
    state.stick = (0, -30_000);
    assert_eq!(pad.moves_in(state, Duration::from_secs(1)), 0);
    // The ones released count again, the others not yet.
    assert_eq!(pad.hold("LT"), []);
    assert_eq!(pad.hold("LT A"), [Input::Press(Button::A)]);
    assert_eq!(pad.hold("A"), []);
    assert_eq!(pad.hold("A LT"), [Input::LtHeld(true)]);
}

#[test]
fn the_capture_sees_everything_that_is_down() {
    let mut pad = Pad::default();
    let listening = Listening {
        in_front: true,
        shortcuts: Vec::new(),
    };
    let mut downs = Vec::new();
    for (step, names) in ["", "LB", "LB A", "LB A LT", "A LT", ""].iter().enumerate() {
        let now = STEP * u32::try_from(step).unwrap();
        for input in pad.read(held(names), now, &listening) {
            if let Input::Down(all) = input {
                downs.push(all.names().join(" "));
            }
        }
    }
    assert_eq!(downs, ["LB", "A LB", "A LB LT", "A LT", ""]);
}
