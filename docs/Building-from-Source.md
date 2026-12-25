# Building from Source

For development or advanced users. Most people should use a [Release](https://github.com/Matteo842/SaveState/releases/latest) or WinGet instead.

> **Note:** Code pull requests are **not** accepted at this time. See [CONTRIBUTING.md](../CONTRIBUTING.md). Issues and feedback are welcome.

SaveState 4 is written in **Rust**; its window is a **React** page shown by [Tauri 2](https://tauri.app).

## Prerequisites

- **Git**
- **Rust** 1.100 or newer ([rustup](https://rustup.rs))
- **Node.js** 22 or newer, and **pnpm** 12 (`npm install -g pnpm`)
- **Windows** 10/11: the *Desktop development with C++* tools of Visual Studio
- **Linux** (Ubuntu 22.04 or newer):

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libxdo-dev libssl-dev libudev-dev libayatana-appindicator3-dev patchelf file
```

## Build

```bash
git clone https://github.com/Matteo842/SaveState.git
cd SaveState/apps/savestate-gui
pnpm install --frozen-lockfile
pnpm tauri build --no-bundle
```

The program is `target/release/SaveState.exe` (`target/release/SaveState` on Linux). For the Linux AppImage use `pnpm tauri build` instead.

Two things need keys that are not in the repository, so a build of yours does not have them: **Google Drive** and the **automatic update**. Everything else works.

## Develop

A development build never opens your real profiles: it works on a copy with pretended games.

```bash
pnpm sandbox:create
pnpm sandbox
```

Checks, from the main folder:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

and from `apps/savestate-gui`:

```bash
pnpm check
```

## Where things are

| Folder | Content |
|--------|---------|
| `apps/savestate-gui` | The window: Tauri in `src/`, the React page in `ui/` |
| `apps/savestate-cli` | The same functions from the command line, for tests |
| `crates/` | The parts of the program: backups, emulators, save search, cloud, ... ([list](../crates/README.md)) |
| `lang/`, `icons/` | Translations and icons |
| `docs/rust-rewrite/` | Design notes (in Italian) |

## SaveState 3 (Python)

The Python code of SaveState 3 is in the branch [`3.x`](https://github.com/Matteo842/SaveState/tree/3.x). It gets no new features.
