//! One controller: from "which buttons are down now" to what the user
//! meant. Nothing here knows the time or the hardware: both are given, so
//! every rule can be tested.
//!
//! The numbers are the 3.x ones (`controller_manager.py`).

use std::time::Duration;

use crate::button::{Button, Buttons};

/// Of 32767: a stick at rest is never exactly at 0.
pub const DEAD_ZONE: i16 = 8000;
/// A direction kept down moves again after this long...
pub const FIRST_REPEAT: Duration = Duration::from_millis(450);
/// ...and then this often.
pub const NEXT_REPEAT: Duration = Duration::from_millis(120);
/// Of 255: a trigger counts as pressed above this...
pub const TRIGGER_DOWN: u8 = 128;
/// ...and as released below this, so a finger that trembles near the
/// threshold does not press many times.
const TRIGGER_UP: u8 = 100;
/// The same for the stick.
const STICK_BACK: i16 = 6500;

/// What the hardware says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadState {
    /// Without the triggers, which are axes.
    pub buttons: Buttons,
    pub left_trigger: u8,
    pub right_trigger: u8,
    /// Left stick, right and up are positive.
    pub stick: (i16, i16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// What the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A button went down (never again while it stays down).
    Press(Button),
    /// The arrows or the left stick; `repeat`: still kept down.
    Move { to: Direction, repeat: bool },
    /// LT is down alone, or not any more.
    LtHeld(bool),
    /// LT and RT together.
    BothTriggers,
    /// The buttons of the shortcut with this number.
    Shortcut(usize),
    /// Everything that is down now, for the capture of a new shortcut.
    Down(Buttons),
}

/// A combination the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// Its number for the caller.
    pub id: usize,
    pub buttons: Buttons,
    /// Also while SaveState is not in front.
    pub in_background: bool,
}

/// What is listened to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listening {
    /// The SaveState window is in front. Otherwise the buttons are for
    /// another program: only the shortcuts marked for it count.
    pub in_front: bool,
    pub shortcuts: Vec<Shortcut>,
}

impl Listening {
    fn shortcuts(&self) -> impl Iterator<Item = &Shortcut> {
        self.shortcuts
            .iter()
            .filter(|shortcut| self.in_front || shortcut.in_background)
            .filter(|shortcut| !shortcut.buttons.is_empty())
    }

    /// Nothing a button could do: no reason to read them.
    pub fn is_deaf(&self) -> bool {
        self.shortcuts().next().is_none() && !self.in_front
    }
}

#[derive(Debug, Clone, Copy)]
struct Moving {
    to: Direction,
    from_arrows: bool,
    next: Duration,
}

/// Follows one controller.
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four facts that do not depend on each other"
)]
pub struct Pad {
    down: Buttons,
    /// Down since before we listened: nothing until they are released.
    ignored: Buttons,
    started: bool,
    stick: Option<Direction>,
    /// The stick was already pushed when we started to listen.
    stick_ignored: bool,
    moving: Option<Moving>,
    lt_held: bool,
    /// Waits for the release: the button is also part of a longer shortcut.
    pending: Option<Input>,
    /// A shortcut was used: nothing more until every button is released.
    used: bool,
}

impl Pad {
    /// Forgets what is down now: it was pressed for someone else. Called
    /// when the window comes to the front or goes away.
    pub fn start_over(&mut self) {
        *self = Self::default();
    }

    /// The next reading, `now` from any fixed moment.
    pub fn read(&mut self, state: PadState, now: Duration, listening: &Listening) -> Vec<Input> {
        let raw = self.with_triggers(state);
        let stick = stick_direction(state.stick, self.stick);
        if !self.started {
            self.started = true;
            self.ignored = raw;
            self.stick_ignored = stick.is_some();
        }
        self.ignored = self.ignored.and(raw);
        self.stick_ignored &= stick.is_some();
        self.stick = stick;

        let mut out = Vec::new();
        let down = raw.without(self.ignored);
        let before = self.down;
        let pressed = down.without(before);
        let released = before.without(down);
        if down != before && listening.in_front {
            out.push(Input::Down(down));
        }
        if !released.is_empty() {
            self.release(released, down, &mut out);
        }
        // One by one, so two buttons of the same reading are a combination
        // and not two presses.
        self.down = before.and(down);
        for button in pressed.iter() {
            self.down = self.down.with(button);
            self.press(button, now, listening, &mut out);
        }
        self.repeat(now, &mut out);
        if !listening.in_front {
            out.retain(|input| matches!(input, Input::Shortcut(_)));
        }
        out
    }

    fn with_triggers(&self, state: PadState) -> Buttons {
        let pulled = |value: u8, button: Button| {
            let was = self.down.has(button) || self.ignored.has(button);
            value > if was { TRIGGER_UP } else { TRIGGER_DOWN }
        };
        let mut buttons = state.buttons;
        if pulled(state.left_trigger, Button::Lt) {
            buttons = buttons.with(Button::Lt);
        }
        if pulled(state.right_trigger, Button::Rt) {
            buttons = buttons.with(Button::Rt);
        }
        buttons
    }

    fn release(&mut self, released: Buttons, down: Buttons, out: &mut Vec<Input>) {
        if let Some(input) = self.pending.take() {
            self.used |= matches!(input, Input::Shortcut(_));
            out.push(input);
        }
        if self.lt_held && released.has(Button::Lt) {
            self.lt_held = false;
            out.push(Input::LtHeld(false));
        }
        if down.is_empty() {
            self.used = false;
        }
    }

    fn press(
        &mut self,
        button: Button,
        now: Duration,
        listening: &Listening,
        out: &mut Vec<Input>,
    ) {
        if self.used {
            return;
        }
        let own = self.own_input(button, out);
        let exact = listening
            .shortcuts()
            .find(|shortcut| shortcut.buttons == self.down)
            .map(|shortcut| Input::Shortcut(shortcut.id));
        // More of the same reading to come, or a longer shortcut is possible.
        let longer = listening
            .shortcuts()
            .any(|shortcut| shortcut.buttons != self.down && shortcut.buttons.contains(self.down));
        match (exact, longer) {
            (Some(shortcut), false) => {
                self.pending = None;
                self.used = true;
                self.moving = None;
                out.push(shortcut);
            }
            (Some(shortcut), true) => self.pending = Some(shortcut),
            (None, true) => {
                // The first button waits; what it does alone is lost only
                // when the combination is completed.
                if self.pending.is_none() {
                    self.pending = own;
                }
            }
            (None, false) => {
                if let Some(first) = self.pending.take() {
                    out.push(first);
                }
                if let Some(Input::Move { to, .. }) = own {
                    self.moving = Some(Moving {
                        to,
                        from_arrows: true,
                        next: now + FIRST_REPEAT,
                    });
                }
                out.extend(own);
            }
        }
    }

    /// What the button does when it is not part of a shortcut.
    fn own_input(&mut self, button: Button, out: &mut Vec<Input>) -> Option<Input> {
        let to = |to| Some(Input::Move { to, repeat: false });
        match button {
            Button::Up => to(Direction::Up),
            Button::Down => to(Direction::Down),
            Button::Left => to(Direction::Left),
            Button::Right => to(Direction::Right),
            Button::Lt | Button::Rt => {
                if self.down.has(Button::Lt) && self.down.has(Button::Rt) {
                    if self.lt_held {
                        self.lt_held = false;
                        out.push(Input::LtHeld(false));
                    }
                    return Some(Input::BothTriggers);
                }
                if button == Button::Lt {
                    self.lt_held = true;
                    out.push(Input::LtHeld(true));
                }
                None
            }
            other => Some(Input::Press(other)),
        }
    }

    fn repeat(&mut self, now: Duration, out: &mut Vec<Input>) {
        let arrow = |to| match to {
            Direction::Up => Button::Up,
            Direction::Down => Button::Down,
            Direction::Left => Button::Left,
            Direction::Right => Button::Right,
        };
        let stick = self.stick.filter(|_| !self.stick_ignored && !self.used);
        if let Some(moving) = self.moving {
            let on = if moving.from_arrows {
                self.down.has(arrow(moving.to))
            } else {
                stick == Some(moving.to)
            };
            if !on {
                self.moving = None;
            }
        }
        match (&mut self.moving, stick) {
            (Some(moving), _) => {
                if now >= moving.next {
                    // From now, not from the planned moment: after a pause
                    // of the computer the moves do not come all together.
                    moving.next = now + NEXT_REPEAT;
                    out.push(Input::Move {
                        to: moving.to,
                        repeat: true,
                    });
                }
            }
            (None, Some(to)) => {
                self.moving = Some(Moving {
                    to,
                    from_arrows: false,
                    next: now + FIRST_REPEAT,
                });
                out.push(Input::Move { to, repeat: false });
            }
            (None, None) => {}
        }
    }
}

fn stick_direction((x, y): (i16, i16), was: Option<Direction>) -> Option<Direction> {
    let strength = |to| {
        let value = match to {
            Direction::Right => x,
            Direction::Left => x.saturating_neg(),
            Direction::Up => y,
            Direction::Down => y.saturating_neg(),
        };
        i32::from(value)
    };
    let strongest = [
        Direction::Up,
        Direction::Down,
        Direction::Left,
        Direction::Right,
    ]
    .into_iter()
    .max_by_key(|to| strength(*to))
    .filter(|to| strength(*to) > i32::from(DEAD_ZONE));
    match was {
        // The other axis must be clearly stronger: a diagonal does not jump
        // between two directions.
        Some(was)
            if strength(was) > i32::from(STICK_BACK)
                && strongest.is_none_or(|to| strength(to) < strength(was) * 3 / 2) =>
        {
            Some(was)
        }
        _ => strongest,
    }
}
