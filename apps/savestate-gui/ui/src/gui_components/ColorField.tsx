// ColorField.tsx — one main color in the editor of the themes: a square that
// opens three sliders, the code of the color for who has one, and the button
// that puts it back. The words of the colors are here too.

import { type CSSProperties, useState } from "react";
import { type Hsl, hexOfHsl, hslOf } from "../common/colors";
import { tr } from "../common/i18n";
import type { ColorName } from "../common/themeColors";
import { typedColor } from "../common/userThemes";
import { WarningGlyph } from "./svg_icons";

export type EditedColor = ColorName | "glow";

export interface ColorWords {
  name: EditedColor;
  title: string;
  hint: string;
}

/** The colors as the user meets them, in groups. */
export function colorGroups(): { title: string; colors: ColorWords[] }[] {
  return [
    {
      title: tr("Backgrounds"),
      colors: [
        { name: "window", title: tr("Window"), hint: tr("Behind everything.") },
        { name: "bar", title: tr("Title bar"), hint: tr("The strip at the top.") },
        { name: "surface", title: tr("Messages and menus"), hint: tr("Questions, menus and notifications.") },
        { name: "field", title: tr("Lists and fields"), hint: tr("The profiles, and where you write.") },
        { name: "button", title: tr("Buttons"), hint: tr("All but the green and the red ones.") },
      ],
    },
    {
      title: tr("Writing"),
      colors: [
        { name: "text", title: tr("Text"), hint: tr("Names, titles and buttons.") },
        { name: "mutedText", title: tr("Secondary text"), hint: tr("Dates, hints and the line at the bottom.") },
      ],
    },
    {
      title: tr("Lines"),
      colors: [
        { name: "border", title: tr("Borders"), hint: tr("Around buttons and fields.") },
        { name: "line", title: tr("Dividers"), hint: tr("Between the parts of the window.") },
      ],
    },
    {
      title: tr("Highlights"),
      colors: [{ name: "accent", title: tr("Main color"), hint: tr("The selected profile, the open section.") }],
    },
    {
      title: tr("Colors with a meaning"),
      colors: [
        { name: "info", title: tr("Information"), hint: tr("Backup, links and news.") },
        { name: "ok", title: tr("All good"), hint: tr("Restore, Save and what is on.") },
        { name: "warning", title: tr("Warning"), hint: tr("What needs your attention.") },
        { name: "danger", title: tr("Danger"), hint: tr("Deletions and errors.") },
      ],
    },
  ];
}

export function glowWords(): ColorWords {
  return { name: "glow", title: tr("Color of the light"), hint: tr("On the row you selected.") };
}

const SLIDERS = [
  { part: "hue", max: 360, label: () => tr("Color") },
  { part: "strength", max: 100, label: () => tr("Intensity") },
  { part: "light", max: 100, label: () => tr("Brightness") },
] as const;

/** What each slider would give, drawn on it. */
function track(part: keyof Hsl, color: Hsl): string {
  const stops = part === "hue" ? [0, 60, 120, 180, 240, 300, 360] : part === "light" ? [0, 25, 50, 75, 100] : [0, 100];
  // On a grey or on black the rainbow would be grey or black too.
  const shown = part === "hue" ? { hue: 0, strength: 90, light: 50 } : color;
  return `linear-gradient(90deg, ${stops.map((stop) => hexOfHsl({ ...shown, [part]: stop })).join(", ")})`;
}

function Picker({ value, near, onChange }: { value: string; near: string[]; onChange: (hex: string) => void }) {
  // The sliders keep their place also where the color says nothing about it:
  // a grey has no hue, black has no strength.
  const [color, setColor] = useState(() => hslOf(value));
  const [shown, setShown] = useState(value);
  if (shown !== value) {
    setShown(value);
    if (hexOfHsl(color) !== value) setColor(hslOf(value));
  }
  const move = (next: Hsl) => {
    setColor(next);
    onChange(hexOfHsl(next));
  };
  return (
    <>
      {SLIDERS.map(({ part, max, label }) => (
        <label key={part} className="color-slider">
          <span>{label()}</span>
          <input
            type="range"
            min={0}
            max={max}
            value={Math.round(color[part])}
            style={{ "--track": track(part, color) } as CSSProperties}
            onChange={(event) => move({ ...color, [part]: Number(event.target.value) })}
          />
        </label>
      ))}
      <div className="color-near" role="group" aria-label={tr("Colors of this theme")}>
        <span>{tr("Colors of this theme")}</span>
        {near.map((hex) => (
          <button key={hex} type="button" className="color-chip" style={{ background: hex }} aria-label={hex} title={hex} onClick={() => onChange(hex)} />
        ))}
      </div>
    </>
  );
}

/** Six digits count while they are typed, three when the field is left. */
function HexInput({ value, label, onChange }: { value: string; label: string; onChange: (hex: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  // Put back, or moved with the sliders: what was typed is old.
  const [shown, setShown] = useState(value);
  if (shown !== value) {
    setShown(value);
    if (typed !== null && typedColor(typed) !== value) setTyped(null);
  }
  const settle = () => {
    const hex = typed === null ? null : typedColor(typed);
    if (hex && hex !== value) onChange(hex);
    setTyped(null);
  };
  return (
    <input
      className="text-input color-hex"
      aria-label={label}
      spellCheck={false}
      maxLength={9}
      value={typed ?? value}
      onChange={(event) => {
        const text = event.target.value;
        setTyped(text);
        const hex = typedColor(text);
        if (hex && text.trim().replace("#", "").length === 6) onChange(hex);
      }}
      onBlur={settle}
      onKeyDown={(event) => event.key === "Enter" && settle()}
    />
  );
}

interface Props {
  words: ColorWords;
  value: string;
  /** As it was when the editor was opened. */
  before: string;
  near: string[];
  open: boolean;
  onOpen: (open: boolean) => void;
  /** The pointer or the focus is on it: the sample shows where it is. */
  onPoint: (name: EditedColor | null) => void;
  onChange: (hex: string) => void;
  /** What cannot be read because of it. */
  warnings: string[];
  /** Parts with a color of their own, that do not follow this one. */
  apart: number;
  onJoin: () => void;
}

export function ColorField({ words, value, before, near, open, onOpen, onPoint, onChange, warnings, apart, onJoin }: Props) {
  const { name, title, hint } = words;
  return (
    <div
      className={`color-field ${open ? "open" : ""}`}
      data-color={name}
      onMouseEnter={() => onPoint(name)}
      onMouseLeave={() => onPoint(null)}
      onFocus={() => onPoint(name)}
      onBlur={() => onPoint(null)}
    >
      <button type="button" className="color-open" aria-expanded={open} onClick={() => onOpen(!open)}>
        <span className="color-swatch" style={{ background: value }} />
        <span className="set-words">
          <span className="set-title">{title}</span>
          <span className="set-hint">{hint}</span>
        </span>
      </button>
      <HexInput value={value} label={tr("Code of the color: {0}", title)} onChange={onChange} />
      <button
        type="button"
        className="color-back"
        disabled={value === before}
        title={tr("Put it back as it was")}
        aria-label={tr("Put it back as it was")}
        onClick={() => onChange(before)}
      >
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M7.5 4 4 7.5 7.5 11M4 7.5h7.5a4.25 4.25 0 0 1 0 8.5H8" />
        </svg>
      </button>
      {warnings.map((text) => (
        <span key={text} className="color-warning">
          <WarningGlyph size={14} />
          <span>{text}</span>
        </span>
      ))}
      {open && (
        <div className="color-picker">
          <Picker value={value} near={near} onChange={onChange} />
          {apart > 0 && (
            <div className="color-apart">
              <span className="set-hint">{tr("Some parts have a color of their own and do not follow this one.")}</span>
              <button type="button" className="panel-button" onClick={onJoin}>
                {tr("Make them follow")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
