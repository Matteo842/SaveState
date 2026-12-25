//! The thread: start, stop, unplugging, broken drivers, and how often it
//! wakes up.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use ss_controller::{
    Button, Buttons, Event, FakeSource, Input, Listening, Pace, PadState, Reader, Shortcut,
};

const PACE: Pace = Pace {
    poll: Duration::from_millis(2),
    look: Duration::from_millis(40),
    after_error: Duration::from_millis(20),
};
/// Only a broken test waits this long.
const SOON: Duration = Duration::from_secs(10);

fn front(in_front: bool) -> Listening {
    Listening {
        in_front,
        shortcuts: Vec::new(),
    }
}

fn start(fake: &FakeSource, listening: Listening, pace: Pace) -> (Reader, Receiver<Event>) {
    let (send, events) = channel();
    let fake = fake.clone();
    let reader = Reader::start(
        move || Ok(Box::new(fake.clone())),
        listening,
        pace,
        move |event| {
            let _ = send.send(event);
        },
    )
    .expect("in time");
    (reader, events)
}

fn press(button: Button) -> Vec<(usize, PadState)> {
    let buttons = Buttons::NONE.with(button);
    vec![(
        0,
        PadState {
            buttons,
            ..PadState::default()
        },
    )]
}

fn nothing_down() -> Vec<(usize, PadState)> {
    vec![(0, PadState::default())]
}

/// The next press, without the other events.
fn next_press(events: &Receiver<Event>) -> Button {
    loop {
        if let Event::Input(Input::Press(button)) = events.recv_timeout(SOON).expect("in time") {
            return button;
        }
    }
}

#[test]
fn plugging_and_unplugging_is_told() {
    let fake = FakeSource::default();
    let (_reader, events) = start(&fake, front(true), PACE);
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(0));
    // Plugged in with A already down: it was not meant for us.
    fake.set(press(Button::A));
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(1));
    fake.set(nothing_down());
    std::thread::sleep(PACE.poll * 10);
    fake.set(press(Button::B));
    assert_eq!(next_press(&events), Button::B);
    fake.set(Vec::new());
    let rest = std::iter::from_fn(|| events.recv_timeout(SOON).ok());
    let told = rest
        .into_iter()
        .find(|event| matches!(event, Event::Connected(_)));
    assert_eq!(told, Some(Event::Connected(0)));
}

#[test]
fn coming_to_the_front_needs_a_release_first() {
    let fake = FakeSource::default();
    fake.set(press(Button::A));
    let (reader, events) = start(&fake, front(false), PACE);
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(1));
    reader.listen(front(true));
    std::thread::sleep(PACE.poll * 20);
    assert_eq!(events.try_iter().count(), 0);
    fake.set(nothing_down());
    std::thread::sleep(PACE.poll * 20);
    fake.set(press(Button::A));
    assert_eq!(next_press(&events), Button::A);
}

#[test]
fn a_driver_that_fails_or_panics_is_opened_again() {
    let fake = FakeSource::default();
    fake.set(nothing_down());
    let (_reader, events) = start(&fake, front(true), PACE);
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(1));
    fake.fail(true);
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(0));
    fake.fail(false);
    loop {
        if events.recv_timeout(SOON).unwrap() == Event::Connected(1) {
            break;
        }
    }
    fake.panic_once();
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(0));
    assert_eq!(events.recv_timeout(SOON).unwrap(), Event::Connected(1));
}

/// 3.x woke up 30 times per second even with no controller, and while a
/// game was in front with no shortcut to wait for.
#[test]
fn differs_from_3x_it_sleeps_when_there_is_nothing_to_read() {
    let real = Pace::default();
    let while_reading = |pads: Vec<(usize, PadState)>, listening: Listening| {
        let fake = FakeSource::default();
        fake.set(pads);
        let (reader, events) = start(&fake, listening, real);
        events.recv_timeout(SOON).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let reads = fake.reads();
        drop(reader);
        // Stopped: the thread has ended, nothing reads any more.
        let after = fake.reads();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.reads(), after);
        reads
    };
    assert_eq!(while_reading(Vec::new(), front(true)), 1);
    assert_eq!(while_reading(nothing_down(), front(false)), 1);
    let shortcut = Listening {
        in_front: false,
        shortcuts: vec![Shortcut {
            id: 0,
            buttons: Buttons::NONE.with(Button::A).with(Button::Lb),
            in_background: true,
        }],
    };
    assert!(while_reading(nothing_down(), shortcut) > 5);
}

#[test]
fn stopping_does_not_wait_for_the_next_look() {
    let slow = Pace {
        look: Duration::from_secs(3600),
        ..PACE
    };
    let fake = FakeSource::default();
    let (reader, events) = start(&fake, front(true), slow);
    events.recv_timeout(SOON).unwrap();
    let since = std::time::Instant::now();
    drop(reader);
    assert!(since.elapsed() < Duration::from_secs(5));
}
