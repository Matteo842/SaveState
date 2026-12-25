//! The buttons of a controller, with the names 3.x writes in
//! `settings.json` (`controller_shortcut_profiles`).

use std::fmt;

/// In the order 3.x lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Button {
    A,
    B,
    X,
    Y,
    Start,
    View,
    Lb,
    Rb,
    Lt,
    Rt,
    Up,
    Down,
    Left,
    Right,
}

impl Button {
    pub const ALL: [Self; 14] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::Start,
        Self::View,
        Self::Lb,
        Self::Rb,
        Self::Lt,
        Self::Rt,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
    ];

    /// The name in the settings and on the page.
    pub const fn name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::Start => "Start",
            Self::View => "View/Select",
            Self::Lb => "LB",
            Self::Rb => "RB",
            Self::Lt => "LT",
            Self::Rt => "RT",
            Self::Up => "D-Up",
            Self::Down => "D-Down",
            Self::Left => "D-Left",
            Self::Right => "D-Right",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|button| button.name() == name)
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// Some buttons together.
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Buttons(u16);

impl Buttons {
    pub const NONE: Self = Self(0);

    /// The buttons with these names; `None` when one is unknown.
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        names.into_iter().map(Button::from_name).collect()
    }

    #[must_use]
    pub const fn with(self, button: Button) -> Self {
        Self(self.0 | button.bit())
    }

    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn has(self, button: Button) -> bool {
        self.0 & button.bit() != 0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Button> {
        Button::ALL
            .into_iter()
            .filter(move |button| self.has(*button))
    }

    pub fn names(self) -> Vec<&'static str> {
        self.iter().map(Button::name).collect()
    }
}

impl FromIterator<Button> for Buttons {
    fn from_iter<T: IntoIterator<Item = Button>>(buttons: T) -> Self {
        buttons.into_iter().fold(Self::NONE, Self::with)
    }
}

impl fmt::Debug for Buttons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.names().join("+"))
    }
}
