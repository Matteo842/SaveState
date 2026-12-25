// ThemeEditor.tsx — makes a theme or changes one of the user, in place of
// the settings. Every change is on the whole window at once (showTheme);
// "Save theme" writes the file, any other way out leaves all as it was.
//
// Never a trap: when something of the theme being made is hard to read, the
// tools take the plain colors of their side (`safe-part`), the sample and the
// window around them do not.

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Service } from "../api/service";
import { asErrorView } from "../api/types";
import { errorHtml } from "../common/errors";
import { escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { shownTheme, showTheme, takenIds, THEMES, themeName, userThemes } from "../common/theme";
import { BASE_COLORS, type ColorName, detailsOver } from "../common/themeColors";
import { LONGEST_AUTHOR, LONGEST_NAME, readThemeText, type Side, type Theme } from "../common/themeFile";
import { unclear, type Unclear } from "../common/themeReading";
import { freeId, freeName, isSameTheme, themeText } from "../common/userThemes";
import { useLayer } from "../controller/layers";
import type { MessageOptions } from "../dialogs/Dialog";
import { ColorField, colorGroups, type EditedColor, glowWords } from "./ColorField";
import { SwitchRow } from "./SettingsPages";
import { BackGlyph } from "./svg_icons";
import { ThemeSample } from "./ThemeSample";

/** What the editor opens on. */
export interface Edited {
  /** The theme to change, or the copy to start from (`copyOf`). */
  theme: Theme;
  isNew: boolean;
}

/** A new theme starts as the one on screen, whoever made that one. */
export function copyOf(theme: Theme): Theme {
  const names = [...THEMES, ...userThemes()].map(themeName);
  return { ...theme, id: "", name: freeName(tr("My theme"), names), author: null, colors: { ...theme.colors }, details: { ...theme.details } };
}

interface Props {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  edited: Edited;
  /** Writes the file; it throws an ErrorView. */
  onSave: (theme: Theme) => Promise<void>;
  onClose: () => void;
  /** The Home is in view, to look at it: nothing there can be used. */
  onLook: (looking: boolean) => void;
}

/** The words next to a color that makes something hard to read. */
function warningsOf(name: EditedColor, problems: Unclear, titles: Map<EditedColor, string>): string[] {
  if (name === "glow") return [];
  const words: string[] = [];
  const others = problems.with[name] ?? [];
  if (name === "text" || name === "mutedText") {
    if (others.length > 0) words.push(tr("Hard to read on: {0}.", others.map((one) => titles.get(one)).join(", ")));
  } else if (others.includes("text")) {
    words.push(tr("The text is hard to read here."));
  } else if (others.includes("mutedText")) {
    words.push(tr("The secondary text is hard to read here."));
  }
  if (problems.lostButtons && (name === "button" || name === "border")) words.push(tr("The buttons cannot be told from the window."));
  return words;
}

export function ThemeEditor({ service, ask, edited, onSave, onClose, onLook }: Props) {
  const { theme: start, isNew } = edited;
  const [draft, setDraft] = useState(start);
  const [nameMissing, setNameMissing] = useState(false);
  const [open, setOpen] = useState<EditedColor | null>(null);
  const [pointed, setPointed] = useState<EditedColor | null>(null);
  const [looking, setLooking] = useState(false);
  const [saving, setSaving] = useState(false);
  const nameField = useRef<HTMLInputElement>(null);
  const tools = useRef<HTMLDivElement>(null);
  const problems = useMemo(() => unclear(draft), [draft]);
  const safeSide = Object.keys(problems.with).length > 0 || problems.lostButtons ? draft.base : undefined;

  const theme: Theme = { ...draft, name: draft.name.trim(), author: draft.author?.trim() || null };
  const changed = !isSameTheme(theme, start);

  // The window follows the draft, and goes back to what it had: not when
  // MainWindow.tsx already shows the saved one.
  const drawn = useRef<Theme | null>(null);
  useLayoutEffect(() => {
    const before = shownTheme();
    return () => {
      if (shownTheme() === drawn.current) showTheme(before);
    };
  }, []);
  useLayoutEffect(() => {
    drawn.current = draft;
    showTheme(draft);
  }, [draft]);

  // SaveState asks before it closes, while there is something to lose.
  useEffect(() => {
    service.setUnsaved(changed).catch(() => {});
    return () => void service.setUnsaved(false).catch(() => {});
  }, [service, changed]);

  const change = (patch: Partial<Theme>) => setDraft((now) => ({ ...now, ...patch }));
  const plain = BASE_COLORS[draft.base];
  /** `glow` without a color: what the switch would turn on. */
  const colorOf = (from: Theme, name: EditedColor): string =>
    name === "glow" ? (from.colors.glow ?? colorOf(from, "accent")) : (from.colors[name] ?? BASE_COLORS[from.base][name]);
  const setColor = (name: EditedColor, hex: string) => setDraft((now) => ({ ...now, colors: { ...now.colors, [name]: hex } }));
  /** As it was: also "not said", so it goes on following the side. */
  const before = (name: EditedColor) =>
    start.colors[name] ?? (name === "glow" ? colorOf(start, name) : plain[name]);
  const setGlow = (on: boolean) => {
    const { glow: _, ...others } = draft.colors;
    change({ colors: on ? { ...others, glow: colorOf(start, "glow") } : others });
    if (on) setOpen("glow");
  };
  const dropDetails = (names: string[]) =>
    change({ details: Object.fromEntries(Object.entries(draft.details).filter(([name]) => !names.includes(name))) });

  const groups = colorGroups();
  const titles = new Map(groups.flatMap(({ colors }) => colors.map(({ name, title }) => [name, title] as [EditedColor, string])));
  const near = [...new Set((Object.keys(plain) as ColorName[]).map((name) => colorOf(draft, name)))];

  /** From the sample: the color opens, and comes in view. */
  const pick = (name: EditedColor) => {
    const wanted = name === "glow" && !draft.colors.glow ? "accent" : name;
    setOpen(wanted);
    requestAnimationFrame(() => tools.current?.querySelector(`[data-color="${wanted}"]`)?.scrollIntoView?.({ block: "nearest" }));
  };

  const look = (on: boolean) => {
    setLooking(on);
    onLook(on);
  };

  const save = async () => {
    if (!theme.name) {
      setNameMissing(true);
      nameField.current?.focus();
      return;
    }
    const others = [...THEMES, ...userThemes()].filter(({ id }) => id !== start.id).map(themeName);
    const name = freeName(theme.name, others);
    // Through the same door as a file of somebody else.
    const read = readThemeText(themeText({ ...theme, id: isNew ? freeId(name, takenIds()) : start.id, name }));
    if (!read.theme) {
      logLine("error", `Theme not saved: ${read.problems.join("; ")}`);
      setNameMissing(true);
      return;
    }
    setSaving(true);
    try {
      await onSave(read.theme);
      logLine("info", `Theme "${read.theme.id}" ${isNew ? "made" : "changed"} in the editor`);
      onClose();
    } catch (error) {
      const view = asErrorView(error);
      logLine("error", `Theme "${read.theme.id}" not saved: ${view.message}`);
      setSaving(false);
      await ask({ title: tr("Save theme"), text: errorHtml(view), rich: true, icon: "warning" });
    }
  };

  const loseChanges = async () => {
    const answer = await ask({
      title: isNew ? tr("New theme") : tr("Edit theme"),
      text: tr("<b>Leave without saving the theme {0}?</b> Its changes are lost.", escapeHtml(theme.name)),
      rich: true,
      icon: "warning",
      buttons: [
        { id: "yes", label: tr("Leave"), danger: true },
        { id: "no", label: tr("Go on editing"), reject: true, isDefault: true },
      ],
    });
    return answer === "yes";
  };
  const cancel = async () => {
    if (saving || (changed && !(await loseChanges()))) return;
    logLine("info", "Theme editor closed without saving");
    onClose();
  };
  const closeProgram = async () => {
    look(false);
    if (await loseChanges()) await service.quit();
    // The question of Rust counts once.
    else await service.setUnsaved(true);
  };

  const latest = useRef({ cancel, closeProgram, look, looking });
  useEffect(() => {
    latest.current = { cancel, closeProgram, look, looking };
  });
  useEffect(() => {
    logLine("info", `Theme editor opened: ${isNew ? "a new theme" : `"${start.id}"`}`);
    // A dialog over the editor keeps Esc for itself (Dialog.tsx).
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (latest.current.looking) latest.current.look(false);
      else void latest.current.cancel();
    };
    window.addEventListener("keydown", onKey);
    let live = true;
    let stop: (() => void) | undefined;
    void service.onCloseAsked(() => void latest.current.closeProgram()).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
      window.removeEventListener("keydown", onKey);
    };
  }, [service, isNew, start.id]);

  const field = (words: ReturnType<typeof glowWords>) => {
    const apart = words.name === "glow" ? [] : detailsOver(words.name, draft.details);
    return (
      <ColorField
        key={words.name}
        words={words}
        value={colorOf(draft, words.name)}
        before={before(words.name)}
        near={near}
        open={open === words.name}
        onOpen={(on) => setOpen(on ? words.name : null)}
        onPoint={setPointed}
        onChange={(hex) => setColor(words.name, hex)}
        warnings={warningsOf(words.name, problems, titles)}
        apart={apart.length}
        onJoin={() => dropDetails(apart)}
      />
    );
  };

  const details = Object.keys(draft.details);
  return (
    <fieldset className="group panel-group theme-editor" hidden={looking}>
      <legend>{isNew ? tr("New theme") : tr("Edit theme")}</legend>
      <div className="editor-columns">
        <div ref={tools} className="editor-tools safe-part" data-theme={safeSide}>
          <label className="editor-line">
            <span>{tr("Name")}</span>
            <input
              ref={nameField}
              className="text-input"
              value={draft.name}
              maxLength={LONGEST_NAME}
              aria-invalid={nameMissing}
              onChange={(event) => {
                setNameMissing(false);
                change({ name: event.target.value });
              }}
            />
            {nameMissing && (
              <span className="set-hint problem" role="alert">
                {tr("Write a name for the theme.")}
              </span>
            )}
          </label>
          <label className="editor-line">
            <span>{tr("Author")}</span>
            <input
              className="text-input"
              value={draft.author ?? ""}
              maxLength={LONGEST_AUTHOR}
              placeholder={tr("If you want to sign it")}
              onChange={(event) => change({ author: event.target.value })}
            />
          </label>
          <label className="editor-line">
            <span>{tr("Kind")}</span>
            <select className="combo" value={draft.base} onChange={(event) => change({ base: event.target.value as Side })}>
              <option value="dark">{tr("Dark")}</option>
              <option value="light">{tr("Light")}</option>
            </select>
            <span className="set-hint">{tr("The colors you do not change are those of this kind.")}</span>
          </label>
          <label className="editor-line">
            <span>{tr("Icons")}</span>
            <select className="combo" value={draft.icons} onChange={(event) => change({ icons: event.target.value as Theme["icons"] })}>
              <option value="classic">{tr("In color")}</option>
              <option value="line">{tr("Thin lines")}</option>
            </select>
          </label>
          {groups.map(({ title, colors }) => (
            <section key={title} className="editor-group">
              <h3>{title}</h3>
              {colors.map(field)}
              {colors[0]!.name === "accent" && (
                <>
                  <SwitchRow title={tr("Light under the selected row")} checked={draft.colors.glow !== undefined} onChange={setGlow} />
                  {draft.colors.glow !== undefined && field(glowWords())}
                </>
              )}
            </section>
          ))}
          {details.length > 0 && (
            <div className="editor-details">
              <span className="set-words">
                <span className="set-hint">{tr("Some parts of this theme have a color of their own. They stay as they are.")}</span>
                {problems.details && <span className="set-hint warning">{tr("One of them makes a text hard to read.")}</span>}
              </span>
              <button type="button" className="panel-button" onClick={() => dropDetails(details)}>
                {tr("Remove them")}
              </button>
            </div>
          )}
        </div>
        <ThemeSample marked={pointed ?? open} onPick={pick} dark={draft.base === "dark"} />
      </div>
      {safeSide && (
        <p className="editor-safe safe-part" data-theme={safeSide} role="status">
          {tr("With these colors something is hard to read, so here you see the plain ones. The rest of the window shows your theme.")}
        </p>
      )}
      <div className="panel-buttons set-buttons safe-part" data-theme={safeSide}>
        <button type="button" className="panel-button editor-look" onClick={() => look(true)}>
          {tr("See the window")}
        </button>
        <span className="set-changed" role="status">
          {changed && tr("Unsaved changes")}
        </span>
        <span className="panel-stretch" />
        <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
          {tr("Save theme")}
        </button>
        <button type="button" className="panel-button" data-pad-key="B" onClick={() => void cancel()}>
          {tr("Cancel")}
        </button>
      </div>
      {looking && createPortal(<LookBar safeSide={safeSide} onBack={() => look(false)} />, document.body)}
    </fieldset>
  );
}

/** Over the Home while it is only looked at: the one thing to press. */
function LookBar({ safeSide, onBack }: { safeSide: Side | undefined; onBack: () => void }) {
  const bar = useRef<HTMLDivElement>(null);
  useLayer(bar);
  return (
    <div ref={bar} className="look-bar safe-part" data-theme={safeSide}>
      <button type="button" className="panel-button" data-pad-key="B" autoFocus onClick={onBack}>
        <BackGlyph size={14} />
        {tr("Back to the editor")}
      </button>
    </div>
  );
}
