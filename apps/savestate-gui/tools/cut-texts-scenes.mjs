// What cut-texts.mjs looks at. `steps`, `helpers` and `scan` run in the page
// (they are sent as text), so they use nothing from outside themselves.

/** A value as JavaScript source: safe also inside a page. */
const quoted = (value) => JSON.stringify(value).replace(/[<>\u2028\u2029]/g, (one) => `\\u${one.charCodeAt(0).toString(16).padStart(4, "0")}`);

const DROP = (names) => `async (h) => { await h.home(); h.drop(${quoted(names)}); await h.shown(".dialog"); }`;
const MENU = (row, label, then = "") =>
  `async (h) => { await h.home(); await h.menu(${quoted(row)}); await h.press(${quoted(label)}); ${then} }`;
const HOME = (label, then = "") => `async (h) => { await h.home(); await h.press(${quoted(label)}); ${then} }`;
/** The end of the search of "Find Games". */
const ALL_FOUND = `await h.shown(".find-all", 9000); await h.sleep(100); await h.shown(".find-page:not(:has(.games-progress))", 9000);`;
const TICK_ALL = `document.querySelector(".find-all input").click(); await h.sleep(50);`;
/** "Find Games" with the category of Steam open. */
const STEAM = (then) => HOME("Find Games", `await h.shown(".find-page .find-tab", 9000); await h.pressTab("Steam"); ${then}`);
// A character opens the search, one line high.
const SEARCH = `h.key("a"); const field = await h.shown(".game-search"); if (field.offsetHeight > 40) throw new Error("the search field is " + field.offsetHeight + " px high");`;
const GAMES = (names) => DROP(names).replace(".dialog", ".games-page");
/** The cloud panel with a service chosen. */
const CLOUD = (provider, then) =>
  `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-panel"); await h.sleep(150); h.choose(".cloud-provider", ${quoted(provider)}); await h.sleep(100); ${then} }`;
const CONFIG = (provider, then = "") => CLOUD(provider, `h.click(await h.shown(".cloud-configure:enabled")); await h.shown(".cloud-dialog"); ${then}`);
/** "Link to RomM" from the row of a profile. */
const ROMM = (profile, button, then = "", wait = ".romm-game") =>
  CLOUD("romm", `h.click([...document.querySelectorAll(".cloud-row")].find((row) => row.innerText.includes(${quoted(profile)})).querySelector(${quoted(button)})); await h.shown(${quoted(wait)}); ${then}`);
const UPDATE = `async (h) => { await h.home(); await h.shown(".update-indicator", 3000).catch(() => null); const mark = document.querySelector(".update-indicator"); if (mark) h.click(mark); else { h.click(document.querySelector(".settings-slot button")); await h.section("Updates"); await h.press("Check for updates"); } await h.shown(".update-dialog"); }`;
const START = `async (h) => { await h.shown(".dialog"); }`;

const THEMES = (then) =>
  `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("Themes"); await h.shown(".theme-card"); ${then} }`;
const THEME = (name, then) =>
  THEMES(`h.click([...document.querySelectorAll(".theme-card")].find((one) => one.querySelector(".theme-title").textContent.startsWith(${quoted(name)}))); await h.sleep(60); ${then}`);
const EDITOR = (then = "") => THEMES(`await h.press("Create theme..."); await h.shown(".theme-editor"); ${then}`);
/** Opens the sliders of a color, in view. */
const COLOR = (name) =>
  `{ const field = document.querySelector('[data-color="${name}"]'); h.click(field.querySelector(".color-open")); await h.sleep(60); field.scrollIntoView({ block: "center" }); }`;
const HEX = (name, hex) =>
  `h.choose('[data-color="${name}"] .color-hex', "${hex}"); await h.sleep(60);`;

/** `hard`: its own theme cannot be read on purpose (mockThemes.ts). It is
 *  looked at only so, and only what must be readable in any case counts. */
export const SCENES = [
  // ---- Home
  { name: "home", steps: `async (h) => { await h.home(); }` },
  { name: "home-empty", query: "empty", steps: `async (h) => { await h.shown(".empty-state"); }` },
  { name: "home-empty-log", query: "empty&log", steps: `async (h) => { await h.shown(".empty-state"); h.click(document.querySelector(".log-button")); await h.shown(".log-panel"); }` },
  { name: "ask-restore-zip", query: "zip", steps: HOME("Restore from ZIP", `await h.shown(".message-box");`) },
  ...["looseNoPlace", "looseOtherSystem", "looseEmulator"].map((code) => ({
    name: `ask-restore-zip-${code}`,
    query: `zip=${code}`,
    steps: HOME("Restore from ZIP", `await h.shown(".message-box");`),
  })),
  { name: "home-one", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); }` },
  { name: "home-several", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.row("Neon Drift", true); await h.row("Lunar Farm", true); }` },
  { name: "home-all", steps: `async (h) => { await h.home(); h.click(document.querySelector(".backup-toggle")); }` },
  { name: "home-search", steps: `async (h) => { await h.home(); h.key("f", { ctrlKey: true }); await h.shown(".search-box"); }` },
  { name: "home-search-typed", steps: `async (h) => { await h.home(); h.key("m"); await h.shown(".search-box"); }` },
  { name: "home-other-program", query: "auto=other", steps: `async (h) => { await h.home(); await h.sleep(300); }` },
  { name: "home-log", query: "log", steps: `async (h) => { await h.home(); h.click(document.querySelector(".log-button")); await h.shown(".log-panel"); }` },
  { name: "home-backup-running", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); h.click(await h.shown(".backup-button:enabled")); await h.shown(".cancel-mode"); }`, settle: 0 },
  { name: "home-toasts-missing", query: "notify=missing", steps: `async (h) => { await h.home(); await h.sleep(600); }` },
  { name: "home-toasts", query: "notify", steps: `async (h) => { await h.home(); await h.sleep(600); }` },
  { name: "home-controller", query: "pad=on", steps: `async (h) => { await h.home(); pad.press("Down"); pad.press("Down"); }` },
  { name: "menu-profile", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.sleep(2200); await h.menu("Hollow Lantern"); }` },
  { name: "menu-group", steps: `async (h) => { await h.home(); await h.menu("Weekend Pack"); }` },
  { name: "menu-several", steps: `async (h) => { await h.home(); await h.row("Neon Drift"); await h.row("Lunar Farm", true); await h.menu("Lunar Farm"); }` },
  { name: "note", steps: MENU("Hollow Lantern", "Edit Note", `await h.shown(".note-popup.editing");`) },
  // ---- Questions
  { name: "ask-delete", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); h.click(await h.shown(".delete-profile")); await h.shown(".message-box"); }` },
  { name: "ask-delete-group", steps: `async (h) => { await h.home(); await h.row("Weekend Pack"); h.click(await h.shown(".delete-profile")); await h.shown(".message-box"); }` },
  { name: "ask-delete-several", steps: `async (h) => { await h.home(); await h.row("Neon Drift"); await h.row("Weekend Pack", true); h.click(await h.shown(".delete-profile")); await h.shown(".message-box"); }` },
  { name: "ask-backup-all", steps: `async (h) => { await h.home(); h.click(document.querySelector(".backup-toggle")); await h.press("Backup All"); await h.shown(".message-box"); }` },
  { name: "ask-restore-several", steps: `async (h) => { await h.home(); await h.row("Neon Drift"); await h.row("Lunar Farm", true); await h.press("Restore"); await h.shown(".message-box"); }` },
  { name: "ask-empty-name", steps: HOME("New Profile...", `await h.press("OK"); await h.sleep(100);`) },
  { name: "ask-wrong-name", steps: HOME("New Profile...", `h.type(".text-input", "???"); await h.press("OK"); await h.sleep(100);`) },
  { name: "ask-library-empty", steps: DROP(["heroic.exe"]) },
  { name: "ask-exists", steps: DROP(["Neon Drift.exe"]) },
  { name: "ask-nothing", query: "steam=many", steps: STEAM(`h.click(await h.shown(".missing .find-choose", 9000)); await h.shown(".message-box", 9000);`) },
  { name: "ask-minecraft-none", query: "minecraft=none", steps: HOME("New Profile...", `h.click(await h.shown(".minecraft-button")); await h.shown(".message-box");`) },
  { name: "ask-tray", query: "tray=off", steps: MENU("Neon Drift", "Edit Profile", `await h.tick("Enable automatic backup"); await h.shown(".message-box");`) },
  { name: "ask-tray-off", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("General"); await h.tick("Minimize to tray on close"); await h.shown(".message-box"); }` },
  { name: "ask-sync", steps: MENU("Clockwork Garden", "Edit Profile", `await h.shown(".process-field"); await h.tick("Sync backups online (upload to cloud)"); await h.shown(".message-box");`) },
  // ---- Backups
  { name: "restore", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Restore"); await h.shown(".list-item"); }` },
  { name: "restore-xemu", query: "xemu", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Restore"); await h.shown(".restore-disk"); }` },
  { name: "restore-xemu-unusable", query: "xemu=unusable", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Restore"); await h.shown(".restore-disk"); }` },
  { name: "restore-group", steps: `async (h) => { await h.home(); await h.row("Weekend Pack"); await h.press("Restore"); await h.shown(".check-item"); }` },
  { name: "manage", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Manage Backups"); h.click(await h.shown(".backup-row[role=option]")); }` },
  { name: "manage-empty", steps: `async (h) => { await h.home(); await h.row("Quiet Meadow"); await h.press("Manage Backups"); await h.shown(".backup-row"); }` },
  { name: "ask-delete-backup", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Manage Backups"); h.click(await h.shown(".backup-row[role=option]")); await h.press("Delete Selected"); await h.shown(".message-box"); }` },
  { name: "ask-delete-backups", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.press("Manage Backups"); await h.shown(".backup-row[role=option]"); await h.press("Delete All"); await h.shown(".message-box"); }` },
  // ---- New profiles
  { name: "new-profile", steps: HOME("New Profile...", `await h.shown(".dialog");`) },
  { name: "new-profile-path", steps: HOME("New Profile...", `h.type(".text-input", "Beta"); await h.press("OK"); await h.shown(".save-path-dialog, .path-choice-dialog");`) },
  { name: "minecraft", steps: HOME("New Profile...", `h.click(await h.shown(".minecraft-button")); await h.shown(".dialog-backdrop:nth-of-type(2), .combo-dialog, .combo-row");`) },
  { name: "drop-one", steps: `async (h) => { await h.home(); h.drop(["Beta.exe"]); await h.shown(".path-choice-dialog"); }` },
  { name: "drop-one-list", steps: `async (h) => { await h.home(); h.drop(["Beta.exe"]); h.click(await h.shown(".path-combo")); await h.shown(".path-combo-list"); }` },
  { name: "drop-manual", steps: `async (h) => { await h.home(); h.drop(["Beta.exe"]); h.click(await h.shown(".path-combo")); h.click([...(await h.shown(".path-combo-list")).children].at(-1)); await h.press("OK"); await h.shown(".save-path-dialog"); }` },
  { name: "games", steps: GAMES(["Alpha.exe", "Neon Drift.exe", "Gamma.exe"]) },
  { name: "drop-searching", steps: `async (h) => { await h.home(); h.drop(["slow.exe"]); await h.shown(".search-overlay"); await h.sleep(500); }` },
  { name: "drop-own-shortcut", steps: DROP(["Backup - Neon Drift.lnk"]) },
  { name: "drop-own-shortcuts", steps: DROP(["Backup - Neon Drift.lnk", "Backup - Lunar Farm.lnk"]) },
  { name: "drop-no-games", steps: DROP(["nogames.exe"]) },
  { name: "backup-failed", query: "fail=tooBig", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); h.click(await h.shown(".backup-button:enabled")); await h.shown(".message-box"); }` },
  { name: "backup-all-failed", query: "fail=notEnoughSpace", steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); await h.row("Neon Drift", true); await h.row("Weekend Pack", true); await h.press("Backup Selected"); await h.shown(".message-box", 9000); }` },
  { name: "games-running", steps: `async (h) => { await h.home(); h.drop(["Alpha.exe", "Neon Drift.exe", "Gamma.exe"]); await h.shown(".games-page"); await h.press("Start Analysis"); await h.sleep(300); }`, settle: 0 },
  { name: "games-search", steps: `async (h) => { await h.home(); h.drop(["Alpha.exe", "Neon Drift.exe"]); await h.shown(".games-page"); ${SEARCH} }` },
  { name: "games-done", steps: `async (h) => { await h.home(); h.drop(["Alpha.exe", "Neon Drift.exe"]); await h.shown(".games-page"); await h.press("Start Analysis"); await h.shown(".games-page .save-button:enabled", 5000); }` },
  { name: "games-shared", steps: `async (h) => { await h.home(); h.drop(["Twin Comets.exe", "Twin Harbor.exe", "Nested Saga.exe", "Beta.exe"]); await h.shown(".games-page"); await h.press("Start Analysis"); await h.shown(".games-page .save-button:enabled", 5000); await h.shown(".game-row-warning"); }` },
  { name: "games-library", steps: GAMES(["playnite.exe"]) },
  { name: "emulator", steps: DROP(["yuzu.exe"]) },
  { name: "emulator-folder", steps: `async (h) => { await h.home(); h.drop(["yuzu.exe"]); await h.shown(".emu-list"); h.click(document.querySelector(".emu-select-row input")); await h.press("Next"); await h.shown(".emu-back-row"); }` },
  // The list is the only window: "Add Game" is there at once.
  ...["xenia", "azahar"].map((key) => ({ name: `emulator-list-${key}`, steps: `async (h) => { await h.home(); h.drop(["${key}.exe"]); await h.shown(".emu-list"); await h.shown(".emulator-dialog .save-button:enabled"); }` })),
  { name: "emulator-users", steps: DROP(["shadps4.exe"]) },
  { name: "emulator-joined", query: "joined", steps: `async (h) => { await h.home(); h.drop(["shadps4.exe"]); await h.shown(".emu-list"); await h.press("Add Game"); await h.shown(".message-box"); }` },
  { name: "emulator-cores", steps: DROP(["retroarch.exe"]) },
  { name: "emulator-core-games", steps: `async (h) => { await h.home(); h.drop(["retroarch.exe"]); await h.shown(".emu-list"); await h.press("Next"); await h.shown(".emu-back-row"); }` },
  { name: "emulator-ares", steps: DROP(["ares.exe"]) },
  { name: "emulator-rom-folder", steps: `async (h) => { await h.home(); h.drop(["sameboy roms.exe"]); await h.shown(".emu-rom-folder"); }` },
  { name: "emulator-rom-folder-cores", steps: `async (h) => { await h.home(); h.drop(["retroarch roms.exe"]); await h.shown(".emu-rom-folder"); }` },
  { name: "emulator-rom-folder-core-games", query: "pad=on", steps: `async (h) => { await h.home(); h.drop(["retroarch roms.exe"]); await h.shown(".emu-rom-folder"); await h.press("Next"); await h.shown(".emu-back-row"); pad.press("Down"); await h.sleep(50); }` },
  { name: "emulator-rom-folder-forgotten", steps: `async (h) => { await h.home(); h.drop(["sameboy roms.exe"]); await h.shown(".emu-rom-folder"); await h.press("Forget"); await h.shown(".message-box"); }` },
  { name: "emulator-roms", steps: DROP(["melonDS.exe"]) },
  { name: "emulator-roms-none", steps: `async (h) => { await h.home(); h.drop(["melonDS.exe"]); await h.press("Choose ROM Folder..."); await h.sleep(700); }` },
  { name: "find-games", steps: HOME("Find Games", `${ALL_FOUND} ${TICK_ALL}`) },
  { name: "find-games-all", query: "find=all", steps: HOME("Find Games", `${ALL_FOUND} ${TICK_ALL}`) },
  { name: "find-games-search", steps: HOME("Find Games", `${ALL_FOUND} ${TICK_ALL} h.key("p"); await h.sleep(100);`) },
  { name: "find-games-running", query: "find=new", steps: HOME("Find Games", `await h.shown(".games-progress", 3000);`), settle: 0 },
  { name: "find-games-new", query: "find=new", steps: HOME("Find Games", `${ALL_FOUND} ${TICK_ALL}`) },
  { name: "find-games-playnite", query: "find=playnite", steps: HOME("Find Games", `${ALL_FOUND} ${TICK_ALL}`) },
  { name: "find-games-none", query: "find=none", steps: HOME("Find Games", `await h.shown(".find-page .games-line"); await h.sleep(1200);`) },
  { name: "find-games-steam", steps: STEAM(`await h.shown(".find-account"); await h.shown(".find-choose", 9000); await h.sleep(300);`) },
  { name: "find-games-steam-one", query: "steam=one", steps: STEAM(`${ALL_FOUND} ${TICK_ALL}`) },
  { name: "find-games-steam-folder", steps: STEAM(`h.click(await h.shown(".waiting .find-choose", 9000)); await h.shown(".dialog", 9000);`) },
  // ---- Editor, groups, scripts
  { name: "editor", steps: MENU("Quiet Meadow", "Edit Profile", `await h.shown(".editor-row");`) },
  { name: "editor-all", steps: MENU("Clockwork Garden", "Edit Profile", `await h.shown(".process-field");`) },
  { name: "editor-interval", steps: MENU("Clockwork Garden", "Edit Profile", `const field = await h.shown(".process-field"); const trigger = field.closest(".sub-body").querySelector("select"); h.choose(trigger, trigger.options[2].value); await h.shown(".interval-row"); for (const box of document.querySelectorAll(".sub-body input[type=checkbox]")) if (!box.checked) box.click();`) },
  { name: "group-new", steps: `async (h) => { await h.home(); await h.row("Neon Drift"); await h.row("Lunar Farm", true); await h.menu("Lunar Farm"); await h.press("Create Group ({0} profiles)", 2); await h.shown(".group-dialog"); }` },
  { name: "group-edit", steps: MENU("Weekend Pack", "Edit Group", `await h.shown(".group-dialog"); document.querySelector(".group-settings input").click();`) },
  { name: "playnite", steps: MENU("Hollow Lantern", "Playnite Script", `await h.shown(".script-dialog");`) },
  { name: "heroic", steps: MENU("Hollow Lantern", "Heroic Script", `await h.shown(".script-dialog");`) },
  // ---- Settings
  { name: "settings", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.shown(".set-row"); }` },
  { name: "settings-general", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("General"); await h.tick("Start with Windows (minimized to tray)").catch(() => {}); }` },
  { name: "settings-games", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("Find Games"); await h.shown(".set-page button:enabled"); }` },
  { name: "settings-interface", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("UI Settings"); }` },
  { name: "settings-themes", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("Themes"); await h.shown(".theme-card"); }` },
  { name: "themes-many", query: "themes=many", steps: THEME("Deep forest", "") },
  { name: "themes-long-name", query: "themes=many", steps: THEME("Arcade", "") },
  { name: "themes-ask-delete", query: "themes=many&theme=forest", steps: THEMES(`await h.press("Delete"); await h.shown(".message-box");`) },
  { name: "themes-export", query: "themes=many", steps: THEMES(`await h.press("Export..."); await h.shown(".message-box");`) },
  { name: "themes-import", query: "themes=many", steps: THEMES(`await h.press("Import..."); await h.sleep(100);`) },
  ...["partly", "broken", "newer", "big", "same", "other", "several"].map((pick) => ({
    name: `themes-import-${pick}`,
    query: `themes=many&pick=${pick}`,
    steps: THEMES(`await h.press("Import..."); await h.shown(".message-box");`),
  })),
  { name: "themes-import-fails", query: "themefail", steps: THEMES(`await h.press("Import..."); await h.shown(".message-box");`) },
  { name: "theme-editor", steps: EDITOR() },
  { name: "theme-editor-middle", steps: EDITOR(`document.querySelector('[data-color="text"]').scrollIntoView();`) },
  { name: "theme-editor-bottom", query: "theme=oled", steps: EDITOR(`document.querySelector(".editor-tools").scrollTop = 9999;`) },
  { name: "theme-editor-picker", steps: EDITOR(COLOR("accent")) },
  { name: "theme-editor-apart", query: "theme=oled", steps: EDITOR(COLOR("ok")) },
  { name: "theme-editor-glow", query: "theme=oled", steps: EDITOR(COLOR("glow")) },
  { name: "theme-editor-warnings", steps: EDITOR(`${HEX("text", "8a8a8a")} ${HEX("mutedText", "555555")} ${HEX("border", "2d2d2d")} ${HEX("button", "2d2d2d")} document.querySelector('[data-color="field"]').scrollIntoView();`) },
  { name: "theme-editor-warnings-text", steps: EDITOR(`${HEX("text", "8a8a8a")} ${HEX("mutedText", "555555")} ${HEX("border", "2d2d2d")} ${HEX("button", "2d2d2d")} document.querySelector('[data-color="text"]').scrollIntoView();`) },
  { name: "theme-editor-no-name", steps: EDITOR(`h.choose(".editor-line .text-input", ""); await h.press("Save theme"); await h.sleep(60);`) },
  { name: "theme-editor-leave", steps: EDITOR(`${HEX("window", "203040")} await h.press("Cancel"); await h.shown(".message-box");`) },
  { name: "theme-editor-fails", query: "themefail", steps: EDITOR(`await h.press("Save theme"); await h.shown(".message-box");`) },
  { name: "theme-editor-look", steps: EDITOR(`await h.press("See the window"); await h.shown(".look-bar");`) },
  { name: "theme-editor-pad", query: "pad=on", steps: EDITOR(`${COLOR("window")} pad.press("Down"); pad.press("Down"); await h.sleep(60);`) },
  { name: "theme-saved", steps: EDITOR(`${HEX("window", "203040")} await h.press("Save theme"); await h.shown(".theme-card");`) },
  { name: "theme-hard", query: "themes=hard&theme=mist", hard: true, steps: `async (h) => { await h.home(); await h.shown(".theme-notice"); }` },
  { name: "theme-hard-ask", query: "themes=hard&theme=mist", hard: true, steps: `async (h) => { await h.home(); await h.row("Hollow Lantern"); h.click(await h.shown(".delete-profile")); await h.shown(".message-box"); }` },
  { name: "theme-hard-editor", query: "themes=hard&theme=mist", hard: true, steps: THEMES(`await h.press("Edit..."); await h.shown(".editor-safe"); ${COLOR("window")}`) },
  { name: "theme-hard-look", query: "themes=hard&theme=mist", hard: true, steps: THEMES(`await h.press("Edit..."); await h.press("See the window"); await h.shown(".look-bar");`) },
  { name: "settings-themes-pad", query: "pad=on", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("Themes"); await h.shown(".theme-card"); pad.press("Down"); pad.press("Right"); await h.sleep(60); pad.press("Down"); await h.sleep(60); }` },
  { name: "settings-updates", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("Updates"); }` },
  { name: "settings-pad", query: "pad=on", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.shown(".set-row"); pad.press("Down"); pad.press("RB"); await h.sleep(60); pad.press("Right"); await h.sleep(60); }` },
  { name: "settings-portable", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); await h.section("General"); await h.tick("Portable Mode"); await h.press("Save"); await h.sleep(100); }` },
  { name: "settings-languages", steps: `async (h) => { await h.home(); h.click(document.querySelector(".settings-slot button")); h.click(await h.shown(".language-button")); await h.shown(".language-selector"); }` },
  { name: "controller", query: "pad=on", steps: `async (h) => { await h.home(); h.click(document.querySelector(".controller-button")); await h.shown(".pad-grid"); }` },
  { name: "controller-none", steps: `async (h) => { await h.home(); h.click(document.querySelector(".controller-button")); await h.shown(".pad-grid"); }` },
  { name: "controller-shortcuts", query: "pad=on", steps: `async (h) => { await h.home(); h.click(document.querySelector(".controller-button")); h.click([...(await h.shown(".pad-tabs")).children].at(-1)); h.click(await h.shown(".pad-add")); }` },
  // ---- Updates and the start
  ...["available", "downloaded", "failed", "flatpak", "nokey", "uptodate", "skipped", "installing"].map((state) => ({ name: `update-${state}`, query: `update=${state}`, steps: UPDATE })),
  { name: "update-busy", query: "update=busy", steps: UPDATE.replace(/}$/, `await h.press("Install and restart"); await h.sleep(100); }`) },
  ...["first", "first-found", "portable", "pointer", "pointer-new", "broken", "locked", "folder", "folder-other", "copy-failed", "old", "old-running", "old-open", "notes"].map((state) => ({ name: `start-${state}`, query: `start=${state}`, steps: START })),
  // ---- Cloud
  { name: "cloud-pad", query: "cloud=ready&pad=on", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); h.click(await h.shown(".cloud-table thead input")); await h.sleep(700); pad.press("Down", 1); await h.sleep(300); }` },
  { name: "cloud", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); }` },
  { name: "cloud-off", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); }` },
  { name: "cloud-off-selected", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); h.click(document.querySelector(".cloud-table thead input")); await h.shown(".cloud-selected"); }` },
  { name: "cloud-one", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); h.click(document.querySelector(".cloud-table tbody input")); await h.shown(".cloud-selected"); }` },
  { name: "cloud-all", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); h.click(document.querySelector(".cloud-table thead input")); h.click(document.querySelector(".cloud-refresh")); h.click(document.querySelector(".cloud-col-state .cloud-sort")); await h.shown(".cloud-selected"); }` },
  { name: "cloud-not-found", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); h.key("z"); h.key("z"); await h.sleep(100); }` },
  { name: "cloud-connecting", query: "cloud=slow", steps: CLOUD("ftp", `h.click(await h.shown(".cloud-connect:enabled")); await h.shown(".cloud-status.waiting");`) },
  { name: "cloud-transfer", query: "cloud=ready", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-table tbody tr"); await h.sleep(2400); h.click(document.querySelector(".cloud-table tbody input")); h.click(await h.shown("[data-pad-key=X]:enabled")); await h.shown(".cloud-transfer"); await h.sleep(900); }`, settle: 0 },
  { name: "cloud-new-service", steps: CLOUD("smb", "") },
  { name: "cloud-damaged", query: "cloud=damaged", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-note"); }` },
  { name: "cloud-nogoogle", query: "cloud=nogoogle", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); await h.shown(".cloud-note"); }` },
  ...["smb", "ftp", "webdav", "git", "romm"].map((provider) => ({ name: `cloud-${provider}`, query: "cloud=saved", steps: CLOUD(provider, "") })),
  ...["smb", "ftp", "webdav", "git", "romm"].map((provider) => ({ name: `cloud-config-${provider}`, query: "cloud=saved", steps: CONFIG(provider) })),
  ...["ftp", "webdav", "git"].map((provider) => ({ name: `cloud-config-${provider}-more`, query: "cloud=saved", steps: CONFIG(provider, `${provider === "git" ? 'h.type("[placeholder^=https]", "https://git.example.com/player/saves.git");' : ""} await h.press("Advanced Options"); await h.sleep(150);`) })),
  { name: "cloud-config-smb-login", query: "cloud=saved", steps: CONFIG("smb", `await h.tick("Use different credentials"); await h.press("Save");`) },
  { name: "cloud-config-ftp-certificate", query: "cloud=error", steps: CONFIG("ftp", `await h.tick("Use FTPS (TLS/SSL encryption)"); await h.tick("Verify SSL Certificate"); await h.press("Test Connection"); await h.shown(".cloud-test.failed");`) },
  { name: "cloud-config-webdav-http", query: "cloud=certificate", steps: CONFIG("webdav", `h.type("[placeholder^=https]", "http://nas.local/remote.php/webdav/"); h.type("[type=password]", "x"); await h.press("Test Connection"); await h.shown(".cloud-test.failed");`) },
  { name: "cloud-config-romm-http", query: "cloud=password", steps: CONFIG("romm", `h.type("[placeholder^=https]", "http://nas.local:8080"); h.type("[type=password]", "x"); await h.press("Test Connection"); await h.shown(".cloud-test.failed");`) },
  { name: "cloud-config-romm-missing", query: "cloud", steps: CONFIG("romm", `await h.press("Test Connection"); await h.shown(".set-hint.problem");`) },
  { name: "romm-link", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup") },
  { name: "romm-link-change", query: "cloud=saved", steps: ROMM("Lunar Farm", ".cloud-linked", `h.type(".text-input", ""); await h.sleep(1300);`) },
  { name: "romm-link-taken", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.type(".text-input", "Lunar"); await h.sleep(1300); h.click(await h.shown(".romm-game")); await h.press("Link"); await h.shown(".message-box");`) },
  { name: "romm-link-error", query: "cloud=error", steps: ROMM("Neon Drift", ".cloud-state.setup", "", ".romm-status.failed") },
  { name: "romm-link-many", query: "cloud=saved", steps: CLOUD("romm", `h.click(await h.shown(".cloud-connect:enabled")); await h.shown(".cloud-status.on"); h.click(document.querySelector(".cloud-table thead input")); h.click(await h.shown("[data-pad-key=X]:enabled")); await h.shown(".romm-link-dialog .romm-game");`) },
  { name: "romm-new", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.click(await h.shown(".romm-add")); await h.shown(".save-button:enabled");`) },
  { name: "romm-new-name", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.click(await h.shown(".romm-add")); await h.shown(".save-button:enabled"); h.type(".romm-new .text-input", "???"); await h.press("Create and link"); await h.shown(".romm-status.failed");`) },
  { name: "romm-new-scan", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.click(await h.shown(".romm-add")); await h.shown(".save-button:enabled"); await h.press("Create and link"); await h.shown(".romm-new .romm-status");`) },
  { name: "romm-new-by-hand", query: "cloud=byhand", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.click(await h.shown(".romm-add")); await h.shown(".save-button:enabled"); await h.press("Create and link"); await h.shown(".romm-new .romm-status");`) },
  { name: "romm-new-forbidden", query: "cloud=noconsoles", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.click(await h.shown(".romm-add")); await h.shown(".romm-status.failed");`) },
  { name: "romm-link-none", query: "cloud=saved", steps: ROMM("Neon Drift", ".cloud-state.setup", `h.type(".text-input", "zzzz"); await h.sleep(1300);`) },
  { name: "romm-connected", query: "cloud=saved", steps: CLOUD("romm", `h.click(await h.shown(".cloud-connect:enabled")); await h.shown(".cloud-status.on"); await h.sleep(150);`) },
  { name: "cloud-config-webdav-missing", query: "cloud", steps: CONFIG("webdav", `await h.press("Test Connection"); await h.shown(".set-hint.problem");`) },
  { name: "cloud-config-ftp-pad", query: "cloud=saved&pad=on", steps: CONFIG("ftp", `for (let step = 0; step < 7; step += 1) { pad.press("Down"); await h.sleep(40); } pad.press("A"); await h.sleep(60); pad.press("Down"); await h.sleep(60);`) },
  { name: "cloud-config-git-tested", query: "cloud=saved", steps: CONFIG("git", `await h.press("Test Connection"); await h.shown(".cloud-test.ok");`) },
  { name: "cloud-test-failed", query: "cloud=error", steps: CONFIG("ftp").replace(/ }$/, ` await h.press("Test Connection"); await h.shown(".cloud-test.failed"); }`) },
  { name: "cloud-google", query: "cloud=nobrowser", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); h.click(await h.shown(".cloud-connect:enabled")); await h.shown(".google-dialog"); }` },
  { name: "cloud-settings", query: "cloud=full", steps: `async (h) => { await h.home(); await h.sleep(1500); await h.press("Cloud Sync"); await h.shown(".cloud-table"); h.click(document.querySelector(".settings-slot button")); await h.section("Sync"); await h.tick("Enable periodic sync"); }` },
  { name: "cloud-settings-space", query: "cloud=full", steps: `async (h) => { await h.home(); await h.sleep(1500); await h.press("Cloud Sync"); await h.shown(".cloud-table"); h.click(document.querySelector(".settings-slot button")); await h.section("Space"); await h.tick("Limit backups per profile"); await h.sleep(1100); }` },
  { name: "cloud-settings-connection", query: "cloud=full", steps: `async (h) => { await h.home(); await h.sleep(1500); await h.press("Cloud Sync"); await h.shown(".cloud-table"); h.click(document.querySelector(".settings-slot button")); await h.section("Connection"); await h.tick("Limit bandwidth"); }` },
  { name: "cloud-link", steps: `async (h) => { await h.home(); await h.press("Cloud Sync"); (await h.shown("[data-pad-double]")).dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await h.shown(".link-paths"); }` },
];

/** What `steps` gets: words in the language of the page, waits, clicks. */
export function helpers() {
  // The preview leaves it there (ui/src/api/mock.ts).
  const { tr } = window;
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (look, what, ms = 4000) => {
    for (const end = performance.now() + ms; performance.now() < end; await sleep(20)) {
      const now = look();
      if (now) return now;
    }
    throw new Error(`never shown: ${what}`);
  };
  const shown = (selector, ms) =>
    until(() => [...document.querySelectorAll(selector)].findLast((one) => one.getBoundingClientRect().width > 0), selector, ms);
  const click = (element, init = {}) => {
    for (const type of ["mousedown", "mouseup", "click"]) {
      element.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, ...init }));
    }
  };
  const set = (field, value) => {
    const kind = field instanceof HTMLSelectElement ? HTMLSelectElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(field, value);
    field.dispatchEvent(new Event(field instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  };
  const rowOf = (name) => document.querySelector(`.profile-row[data-id="${name}"]`);
  return {
    sleep,
    shown,
    click,
    /** The checkbox with this label. */
    tick: async (label) => {
      const boxes = () => [...document.querySelectorAll("label input[type=checkbox]")];
      const words = (box) => (box.closest("label").querySelector(".set-title") ?? box.closest("label")).textContent.trim();
      (await until(() => boxes().find((box) => words(box) === tr(label)), label)).click();
      await sleep(20);
    },
    /** Opens a section of the settings. */
    section: async (label) => {
      await shown(".set-tab");
      click([...document.querySelectorAll(".set-tab")].find((one) => one.textContent.trim() === tr(label)));
      await sleep(20);
    },
    /** Opens a category of "Find Games". */
    pressTab: async (name) => {
      click([...document.querySelectorAll(".find-tab")].find((one) => one.textContent.startsWith(name)));
      await sleep(20);
    },
    home: () => shown(".profile-row"),
    /** Presses the button (or menu line) with this English text. */
    press: async (label, ...values) => {
      const text = tr(label, ...values).trim();
      const root = () => [...document.querySelectorAll(".dialog, .context-menu, .panel-group")].at(-1) ?? document;
      click(await until(() => [...root().querySelectorAll("button:enabled")].find((one) => one.textContent.trim() === text), `button "${label}"`));
      await sleep(30);
    },
    row: (name, ctrlKey = false) => {
      click(rowOf(name), { ctrlKey });
      return sleep(20);
    },
    menu: (name) => {
      rowOf(name).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
      return sleep(20);
    },
    key: (key, init) => window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...init })),
    type: (selector, text) => set([...document.querySelectorAll(`.dialog ${selector}`)].at(-1), text),
    choose: (target, value) => set(typeof target === "string" ? document.querySelector(target) : target, value),
    drop: (names) => {
      const dataTransfer = new DataTransfer();
      for (const name of names) dataTransfer.items.add(new File(["x"], name));
      for (const type of ["dragenter", "dragover", "drop"]) {
        document.body.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer }));
      }
    },
  };
}

/** Every text on screen: is it whole, alone in its place, and readable? */
export function scan(hard) {
  // Names, paths and notes of the user can be longer than any window: dots.
  const USER_TEXT = ".profile-name, .game-row-path, .emu-rom-path, .cloud-name, .cloud-place, .note-name, .path-combo-text, .path-combo-item, .process-list li, .game-card, .item-text, .log-line, .notification-card, .theme-title, .theme-author, .sample-name, .sample-when";
  // A text must stay inside these, also when nothing cuts it.
  const FRAMES = "button, fieldset, legend, th, td, .cell, .dialog, .dialog-title, .set-row, .set-page, .sub-body, .group-body, .pad-slot, .pad-button-name, .panel-body";
  const TOLERANCE = 1.5;
  const problems = [];
  const pathOf = (element) => {
    const names = [];
    for (let at = element; at && at.id !== "root" && names.length < 3; at = at.parentElement) {
      names.unshift(at.tagName.toLowerCase() + [...at.classList].slice(0, 2).map((one) => `.${one}`).join(""));
    }
    return names.join(" > ");
  };
  const report = (kind, element, text, detail) => problems.push({ kind, element: pathOf(element), text: text.trim().replace(/\s+/g, " ").slice(0, 90), detail });

  // ---- Text drawn by the page
  const layerOf = (element) => element.closest(".dialog-backdrop, .context-menu, .language-selector, .note-popup, .drop-overlay, .path-combo-list, .process-list, .notification-card, .look-bar") ?? document.body;
  const rgb = (value) => {
    const [r, g, b, a = 1] = (value.match(/[\d.]+/g) ?? [0, 0, 0, 0]).map(Number);
    return { r, g, b, a };
  };
  const over = (top, below) => ({
    r: top.r * top.a + below.r * (1 - top.a),
    g: top.g * top.a + below.g * (1 - top.a),
    b: top.b * top.a + below.b * (1 - top.a),
    a: 1,
  });
  const light = ({ r, g, b }) => {
    const part = (value) => (value / 255 <= 0.04045 ? value / 255 / 12.92 : ((value / 255 + 0.055) / 1.055) ** 2.4);
    return 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b);
  };
  const backgroundOf = (element) => {
    const layers = [];
    for (let at = element; at; at = at.parentElement) {
      const style = getComputedStyle(at);
      if (style.backgroundImage !== "none" && !at.matches("select, input")) return null;
      const color = rgb(style.backgroundColor);
      if (color.a > 0) layers.push(color);
      if (color.a === 1) break;
    }
    return layers.reverse().reduce((below, top) => over(top, below), { r: 255, g: 255, b: 255, a: 1 });
  };
  const placed = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.data;
    const element = node.parentElement;
    if (!text.trim() || !element || element.closest("option, script, style, textarea")) continue;
    if (!element.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const rects = [...range.getClientRects()].filter((rect) => rect.width > 0);
    if (rects.length === 0) continue;
    const box = {
      left: Math.min(...rects.map((rect) => rect.left)),
      right: Math.max(...rects.map((rect) => rect.right)),
      top: Math.min(...rects.map((rect) => rect.top)),
      bottom: Math.max(...rects.map((rect) => rect.bottom)),
    };
    let [horizontal, vertical, scrolled, hidden] = [true, true, false, false];
    for (let at = element; at && at !== document.documentElement && (horizontal || vertical); at = at.parentElement) {
      const style = getComputedStyle(at);
      const outer = at.getBoundingClientRect();
      // Over the whole window: what is around it in the page does not matter.
      const loose = style.position === "fixed" || at.matches(".path-combo-list, .process-list");
      const frame = at.matches(FRAMES);
      const wide = Math.max(outer.left - box.left, box.right - outer.right);
      const high = Math.max(outer.top - box.top, box.bottom - outer.bottom);
      const user = Boolean(element.closest(USER_TEXT));
      if (horizontal && wide > TOLERANCE && style.display !== "inline") {
        if (["auto", "scroll"].includes(style.overflowX)) {
          if (!user) report("sideways", element, text, `${Math.round(wide)} px to scroll to`);
          horizontal = false;
        } else if (style.overflowX !== "visible") {
          if (!user) report("cut", element, text, `${Math.round(wide)} px too long`);
          // Only the part before the dots is on screen.
          else [box.left, box.right] = [Math.max(box.left, outer.left), Math.min(box.right, outer.right)];
          horizontal = false;
        } else if (frame) {
          report("outside", element, text, `${Math.round(wide)} px out of ${pathOf(at)}`);
          horizontal = false;
        }
      }
      if (vertical && high > TOLERANCE + 2 && style.display !== "inline") {
        if (["auto", "scroll"].includes(style.overflowY)) {
          scrolled = true;
          vertical = false;
          if (box.top >= outer.bottom || box.bottom <= outer.top) hidden = true;
        } else if (style.overflowY !== "visible") {
          report("cut", element, text, `${Math.round(high)} px too high`);
          vertical = false;
        } else if (frame) {
          report("outside", element, text, `${Math.round(high)} px out of ${pathOf(at)}`);
          vertical = false;
        }
      }
      if (loose) break;
    }
    if (hidden) continue;
    if (box.right > innerWidth + TOLERANCE || box.left < -TOLERANCE || (!scrolled && (box.bottom > innerHeight + TOLERANCE || box.top < -TOLERANCE))) {
      report("outside", element, text, "out of the window");
    }
    const layer = layerOf(element);
    // The rows of a list pass under its header.
    if (!scrolled && !element.closest(".profile-header, .backup-header, th")) placed.push({ element, text, rects, layer, whole: !element.closest(USER_TEXT) });

    // ---- Readable
    const off = element.closest(":disabled, .disabled, .dimmed, [data-pad-section]") || element.closest("label:has(:disabled)");
    if (!off) {
      const behind = backgroundOf(element);
      if (behind) {
        const [a, b] = [light(over(rgb(getComputedStyle(element).color), behind)), light(behind)];
        const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        // The sample shows the theme as it is; so does the window of a hard one.
        const counts = !element.closest(".theme-sample") && (!hard || element.closest(".safe-part, .dialog-backdrop"));
        if (contrast < 2.5 && counts) report("pale", element, text, `contrast ${contrast.toFixed(2)}`);
      }
    }
  }

  // ---- One text over another
  // Line by line: two bold words of one paragraph have boxes that cross.
  const cross = (some, others) =>
    some.some((a) =>
      others.some((b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 2 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 4),
    );
  const inList = (element) => {
    for (let at = element.parentElement; at; at = at.parentElement) {
      if (["auto", "scroll"].includes(getComputedStyle(at).overflowY)) return true;
    }
    return false;
  };
  const buttons = [...document.querySelectorAll("button")].filter((button) => button.checkVisibility() && !inList(button));
  placed.forEach((one, index) => {
    if (!one.whole) return;
    for (const other of placed.slice(index + 1)) {
      if (one.layer !== other.layer || !other.whole || one.element === other.element) continue;
      if (one.element.contains(other.element) || other.element.contains(one.element)) continue;
      if (cross(one.rects, other.rects)) report("over", one.element, one.text, `over "${other.text.trim().slice(0, 40)}"`);
    }
    // The "+" of "Backup" is a button drawn over another one.
    for (const button of buttons) {
      if (button.contains(one.element) || layerOf(button) !== one.layer) continue;
      if (cross(one.rects, [button.getBoundingClientRect()])) report("over", one.element, one.text, `under ${pathOf(button)}`);
    }
  });

  // ---- Fields: their text is drawn by the browser
  const pen = document.createElement("canvas").getContext("2d");
  for (const field of document.querySelectorAll("select, input[placeholder]")) {
    if (!field.checkVisibility()) continue;
    const style = getComputedStyle(field);
    pen.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    const room = field.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const texts = field instanceof HTMLSelectElement ? [...field.options].map((one) => one.textContent) : [field.placeholder];
    for (const text of new Set(texts)) {
      const width = pen.measureText(text).width;
      if (width > room + 1) report("field", field, text, `${Math.round(width - room)} px too long`);
    }
  }
  return problems;
}
