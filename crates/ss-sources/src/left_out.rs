//! The dropped items that do not become games, for the log: one INFO line
//! for each reason, with the first names; every name at DEBUG.

use std::fmt::Write as _;

pub(crate) const OWN_SHORTCUT: &str = "a backup shortcut made by SaveState";
pub(crate) const FOLDER: &str = "a folder inside the dropped one";
pub(crate) const FOLDER_WITH_OTHERS: &str = "a folder dropped together with other items";
pub(crate) const LINK_TO_FOLDER: &str = "a shortcut to a folder";
pub(crate) const UNREADABLE_LINK: &str = "a shortcut that cannot be read";
pub(crate) const TARGET_NOT_A_PROGRAM: &str = "a shortcut that does not start a program";
pub(crate) const NOT_A_PROGRAM: &str = "not a program or a shortcut";
pub(crate) const WEBSITE: &str = "a link that is not of a game launcher";
pub(crate) const STEAM_NOT_INSTALLED: &str = "a Steam game that is not installed";
pub(crate) const EMULATOR: &str = "an emulator: drop it alone";
pub(crate) const LINK_WITH_OTHERS: &str = "a link dropped together with other items";

/// How many names a line of the log shows.
const NAMES: usize = 5;

#[derive(Default)]
pub(crate) struct LeftOut {
    reasons: Vec<(&'static str, usize, Vec<String>)>,
}

impl LeftOut {
    pub(crate) fn add(&mut self, item: &str, reason: &'static str) {
        tracing::debug!("Left out '{item}': {reason}");
        let name = item.rsplit(['/', '\\']).next().unwrap_or(item);
        let at = self
            .reasons
            .iter()
            .position(|(known, ..)| *known == reason)
            .unwrap_or_else(|| {
                self.reasons.push((reason, 0, Vec::new()));
                self.reasons.len() - 1
            });
        let (_, count, names) = &mut self.reasons[at];
        *count += 1;
        if names.len() < NAMES {
            names.push(name.to_owned());
        }
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.reasons
            .iter()
            .map(|(reason, count, names)| {
                let items = ss_log::count(*count, "item");
                let mut line = format!("Left out {items}, {reason}: {}", names.join(", "));
                if *count > names.len() {
                    let _ = write!(line, " and {} more", count - names.len());
                }
                line
            })
            .collect()
    }

    /// Writes the lines, when something was left out.
    pub(crate) fn log(&self) {
        for line in self.lines() {
            tracing::info!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_for_each_reason_with_the_first_names() {
        let mut out = LeftOut::default();
        for number in 1..=7 {
            out.add(&format!(r"D:\Games\Game {number}.url"), STEAM_NOT_INSTALLED);
        }
        out.add(r"D:\Games\notes.txt", NOT_A_PROGRAM);
        assert_eq!(
            out.lines(),
            [
                "Left out 7 items, a Steam game that is not installed: Game 1.url, Game 2.url, \
                 Game 3.url, Game 4.url, Game 5.url and 2 more",
                "Left out 1 item, not a program or a shortcut: notes.txt",
            ]
        );
        assert_eq!(LeftOut::default().lines(), Vec::<String>::new());
    }
}
