//! Reads the manifest of Ludusavi.
//!
//! The file is made by a program and always has the same simple shape, one
//! `key:` or `- value` for each line and two spaces for each level, so it is
//! read line by line: a YAML library would be one more thing to trust with a
//! file from the internet. A line with another shape is skipped.
//!
//! ```yaml
//! Game name:
//!   files:
//!     "<winAppData>/Game/*.sav":
//!       tags:
//!         - save
//!       when:
//!         - os: windows
//!           store: steam
//!   installDir:
//!     GameFolder: {}
//!   steam:
//!     id: 123
//! ```

use super::ListedGame;
use crate::py::Os;

/// The part of a game a line belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Files,
    InstallDir,
    Steam,
    Other,
}

/// The part of a path a line belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Tags,
    When,
    Other,
}

/// A path while its lines are read.
#[derive(Default)]
struct SavePath {
    path: String,
    /// It has tags, and one of them is `save`.
    tagged: bool,
    is_save: bool,
    /// Each alternative of `when`, with the system it names.
    when: Vec<Option<String>>,
}

impl SavePath {
    /// Its saves are on this system. A path without tags or conditions
    /// always counts.
    fn counts(&self, os: Os) -> bool {
        let system = match os {
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::MacOs => "mac",
        };
        (self.is_save || !self.tagged)
            && (self.when.is_empty()
                || self
                    .when
                    .iter()
                    .any(|name| name.as_deref().is_none_or(|name| name == system)))
    }
}

struct Reader {
    os: Os,
    games: Vec<ListedGame>,
    game: ListedGame,
    section: Section,
    path: Option<SavePath>,
    detail: Detail,
}

/// The games of the manifest that say something about `os`: where the saves
/// are, or at least the Steam number.
pub fn read(text: &str, os: Os) -> Vec<ListedGame> {
    let mut reader = Reader {
        os,
        games: Vec::new(),
        game: ListedGame::default(),
        section: Section::Other,
        path: None,
        detail: Detail::Other,
    };
    for line in text.lines() {
        reader.line(line);
    }
    reader.end_game();
    reader.games
}

impl Reader {
    fn line(&mut self, line: &str) {
        let body = line.trim();
        if body.is_empty() || body == "---" || body.starts_with('#') {
            return;
        }
        let level = line.len() - line.trim_start_matches(' ').len();
        match (level, self.section) {
            (0, _) => {
                self.end_game();
                self.game.name = key(body);
            }
            (2, _) => {
                self.end_path();
                self.section = match body.split(':').next() {
                    Some("files") => Section::Files,
                    Some("installDir") => Section::InstallDir,
                    Some("steam") => Section::Steam,
                    _ => Section::Other,
                };
            }
            (4, Section::Files) => {
                self.end_path();
                self.path = Some(SavePath {
                    path: key(body),
                    ..SavePath::default()
                });
            }
            (4, Section::InstallDir) => self.game.folders.push(key(body)),
            (4, Section::Steam) => {
                if let Some(id) = body.strip_prefix("id:") {
                    let id = id.trim();
                    if !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()) {
                        self.game.steam_id = Some(id.to_owned());
                    }
                }
            }
            (6, Section::Files) => {
                self.detail = match body {
                    "tags:" => Detail::Tags,
                    "when:" => Detail::When,
                    _ => Detail::Other,
                };
            }
            (_, Section::Files) => self.path_detail(body),
            _ => {}
        }
    }

    fn path_detail(&mut self, body: &str) {
        let Some(path) = &mut self.path else {
            return;
        };
        match self.detail {
            Detail::Tags => {
                path.tagged = true;
                path.is_save |= body == "- save";
            }
            Detail::When => {
                let condition = body.strip_prefix("- ").inspect(|_| path.when.push(None));
                if let Some(os) = condition.unwrap_or(body).strip_prefix("os:")
                    && let Some(alternative) = path.when.last_mut()
                {
                    *alternative = Some(os.trim().to_owned());
                }
            }
            Detail::Other => {}
        }
    }

    fn end_path(&mut self) {
        self.detail = Detail::Other;
        if let Some(path) = self.path.take()
            && path.counts(self.os)
        {
            self.game.saves.push(path.path);
        }
    }

    fn end_game(&mut self) {
        self.end_path();
        self.section = Section::Other;
        let mut game = std::mem::take(&mut self.game);
        if game.name.is_empty() || (game.saves.is_empty() && game.steam_id.is_none()) {
            return;
        }
        if game.saves.is_empty() {
            game.folders.clear();
        }
        self.games.push(game);
    }
}

/// `"a \"name\"":`, `name:` or `name: {}` without marks.
fn key(body: &str) -> String {
    let body = body.strip_suffix("{}").map_or(body, str::trim_end);
    let body = body.strip_suffix(':').unwrap_or(body);
    if let Some(inner) = body.strip_prefix('"').and_then(|b| b.strip_suffix('"')) {
        // The same marks as JSON.
        return serde_json::from_str(body).unwrap_or_else(|_| inner.to_owned());
    }
    match body.strip_prefix('\'').and_then(|b| b.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => body.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"---
"\"Quoted\" Game":
  files:
    "<winAppData>/Quoted/*.sav":
      tags:
        - config
        - save
      when:
        - os: windows
          store: steam
        - os: mac
    "<winAppData>/Quoted/settings.ini":
      tags:
        - config
    "<xdgData>/quoted":
      tags:
        - save
      when:
        - os: linux
    "<base>/anywhere": {}
    "<base>/steam only":
      when:
        - store: steam
  installDir:
    QuotedGame: {}
  launch:
    "<base>/game.exe":
      - when:
          - os: windows
  steam:
    id: 123
Only a number:
  installDir:
    Number: {}
  steam:
    id: 456
Other name:
  alias: Only a number
"#;

    #[test]
    fn keeps_the_save_paths_of_this_system() {
        let games = read(MANIFEST, Os::Windows);
        assert_eq!(
            games,
            [
                ListedGame {
                    name: "\"Quoted\" Game".to_owned(),
                    steam_id: Some("123".to_owned()),
                    folders: vec!["QuotedGame".to_owned()],
                    saves: vec![
                        "<winAppData>/Quoted/*.sav".to_owned(),
                        "<base>/anywhere".to_owned(),
                        "<base>/steam only".to_owned(),
                    ],
                },
                ListedGame {
                    name: "Only a number".to_owned(),
                    steam_id: Some("456".to_owned()),
                    ..ListedGame::default()
                },
            ]
        );
        assert_eq!(read(MANIFEST, Os::Linux)[0].saves[0], "<xdgData>/quoted");
    }

    #[test]
    fn a_page_that_is_not_the_list_has_no_games() {
        for text in ["<html>\n  <body>404</body>\n</html>", ""] {
            assert_eq!(read(text, Os::Windows).len(), 0, "{text}");
        }
    }
}
