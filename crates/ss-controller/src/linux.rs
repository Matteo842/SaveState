//! Linux: evdev through `gilrs`, which knows the buttons of many
//! controllers and works while another program is in front. On the Steam
//! Deck Steam Input shows an Xbox 360 pad.

use gilrs::{Axis, Button as Pressed, Gamepad, Gilrs};

use crate::button::{Button, Buttons};
use crate::pad::PadState;
use crate::source::Source;

pub struct Evdev {
    gilrs: Gilrs,
}

impl Evdev {
    pub fn open() -> Result<Self, String> {
        let gilrs = Gilrs::new().map_err(|error| format!("controllers cannot be read: {error}"))?;
        Ok(Self { gilrs })
    }
}

impl Source for Evdev {
    fn read(&mut self, _look_for_new: bool) -> Result<Vec<(usize, PadState)>, String> {
        // The events update the state `gamepads` shows, and tell about the
        // controllers just connected.
        while self.gilrs.next_event().is_some() {}
        Ok(self
            .gilrs
            .gamepads()
            .map(|(id, pad)| (usize::from(id), pad_state(&pad)))
            .collect())
    }
}

fn pad_state(pad: &Gamepad<'_>) -> PadState {
    let buttons: Buttons = [
        (Button::A, Pressed::South),
        (Button::B, Pressed::East),
        (Button::X, Pressed::West),
        (Button::Y, Pressed::North),
        (Button::Start, Pressed::Start),
        (Button::View, Pressed::Select),
        (Button::Lb, Pressed::LeftTrigger),
        (Button::Rb, Pressed::RightTrigger),
        (Button::Up, Pressed::DPadUp),
        (Button::Down, Pressed::DPadDown),
        (Button::Left, Pressed::DPadLeft),
        (Button::Right, Pressed::DPadRight),
    ]
    .into_iter()
    .filter_map(|(button, pressed)| pad.is_pressed(pressed).then_some(button))
    .collect();
    let trigger = |button| {
        let value = pad
            .button_data(button)
            .map_or(0.0, gilrs::ev::state::ButtonData::value);
        as_byte(value)
    };
    PadState {
        buttons,
        left_trigger: trigger(Pressed::LeftTrigger2),
        right_trigger: trigger(Pressed::RightTrigger2),
        stick: (
            as_stick(pad.value(Axis::LeftStickX)),
            as_stick(pad.value(Axis::LeftStickY)),
        ),
    }
}

/// 0.0 to 1.0, as `XInput` gives it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn as_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0) as u8
}

/// -1.0 to 1.0, as `XInput` gives it.
#[allow(clippy::cast_possible_truncation)]
fn as_stick(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}
