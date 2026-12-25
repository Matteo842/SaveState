//! Windows: `XInput`, as 3.x. It reads also while another program is in
//! front. Controllers that are not Xbox ones work through Steam Input,
//! `DS4Windows` and similar, which show them as an Xbox pad.

use rusty_xinput::{XInputHandle, XInputState, XInputUsageError};

use crate::button::{Button, Buttons};
use crate::pad::PadState;
use crate::source::Source;

const SLOTS: u32 = 4;

pub struct XInput {
    handle: XInputHandle,
    connected: [bool; SLOTS as usize],
}

impl XInput {
    pub fn open() -> Result<Self, String> {
        let handle = XInputHandle::load_default()
            .map_err(|error| format!("XInput cannot be loaded: {error:?}"))?;
        Ok(Self {
            handle,
            connected: [false; SLOTS as usize],
        })
    }
}

impl Source for XInput {
    fn read(&mut self, look_for_new: bool) -> Result<Vec<(usize, PadState)>, String> {
        let mut found = Vec::new();
        for (slot, connected) in (0..SLOTS).zip(self.connected.iter_mut()) {
            // Asking an empty slot is slow: Windows looks at every device.
            if !*connected && !look_for_new {
                continue;
            }
            *connected = match self.handle.get_state(slot) {
                Ok(state) => {
                    found.push((slot as usize, pad_state(&state)));
                    true
                }
                Err(XInputUsageError::DeviceNotConnected) => false,
                Err(error) => return Err(format!("XInput slot {slot}: {error:?}")),
            };
        }
        Ok(found)
    }
}

fn pad_state(state: &XInputState) -> PadState {
    let buttons: Buttons = [
        (Button::A, state.south_button()),
        (Button::B, state.east_button()),
        (Button::X, state.west_button()),
        (Button::Y, state.north_button()),
        (Button::Start, state.start_button()),
        (Button::View, state.select_button()),
        (Button::Lb, state.left_shoulder()),
        (Button::Rb, state.right_shoulder()),
        (Button::Up, state.arrow_up()),
        (Button::Down, state.arrow_down()),
        (Button::Left, state.arrow_left()),
        (Button::Right, state.arrow_right()),
    ]
    .into_iter()
    .filter_map(|(button, down)| down.then_some(button))
    .collect();
    PadState {
        buttons,
        left_trigger: state.left_trigger(),
        right_trigger: state.right_trigger(),
        stick: state.left_stick_raw(),
    }
}
