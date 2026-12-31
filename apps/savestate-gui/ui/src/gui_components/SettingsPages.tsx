// SettingsPages.tsx — the frame of the two settings panels (application and
// cloud): the sections on the left, the options of one section on the right,
// one row each. The right side scrolls and the list on the left has room, so
// a new option never needs a bigger window (Matteo, 2026-12-24).

import { useId, useState, type ReactNode } from "react";
import { tr } from "../common/i18n";

/** Thin lines of one color, on a 20 x 20 grid. */
const SECTION_ICONS = {
  backup: "M3 4h14v4H3zM4.5 8v8.5h11V8M8 11.5h4",
  general: "M10 2.5v7M6 5a6.5 6.5 0 1 0 8 0",
  interface: "M2.5 4h15v12h-15zM2.5 7.5h15M5.5 10.5h4M5.5 13h7",
  games: "M8.5 3.5a5 5 0 1 0 0 10 5 5 0 0 0 0-10ZM12.2 12.2 16.5 16.5",
  themes: "M10 2.75a7.25 7.25 0 0 0 0 14.5c1.3 0 1.8-.9 1.5-1.9-.4-1.3.4-2.4 1.7-2.4h1.5a2.55 2.55 0 0 0 2.55-2.55C17.25 6 14 2.75 10 2.75ZM6.3 10v.1M8 6.6v.1M12 6.4v.1",
  updates: "M10 3v9M6.5 8.5 10 12l3.5-3.5M3.5 13v3.5h13V13",
  connection: "M8 12l4-4M9 5.5l1.5-1.5a3.9 3.9 0 0 1 5.5 5.5L14.5 11M11 14.5 9.5 16A3.9 3.9 0 0 1 4 10.5L5.5 9",
  sync: "M16.5 9A6.7 6.7 0 0 0 4.5 6M4 3v3.5h3.5M3.5 11a6.7 6.7 0 0 0 12 3M16 17v-3.5h-3.5",
  space: "M3.5 5c0-1.5 3-2.5 6.5-2.5s6.5 1 6.5 2.5-3 2.5-6.5 2.5S3.5 6.5 3.5 5ZM3.5 5v10c0 1.5 3 2.5 6.5 2.5s6.5-1 6.5-2.5V5M3.5 10c0 1.5 3 2.5 6.5 2.5s6.5-1 6.5-2.5",
} as const;

export interface SettingsPage {
  id: keyof typeof SECTION_ICONS;
  title: string;
  content: ReactNode;
}

export function SettingsPages({
  title,
  pages,
  railFoot,
  changed,
  startAt,
  children,
}: {
  title: string;
  pages: SettingsPage[];
  /** Under the sections: seen from all of them. */
  railFoot?: ReactNode;
  /** Something is not saved yet. */
  changed: boolean;
  /** The section open at the beginning, when it is not the first one. */
  startAt?: SettingsPage["id"];
  /** The buttons at the bottom. */
  children: ReactNode;
}) {
  const [open, setOpen] = useState(() => Math.max(0, pages.findIndex(({ id }) => id === startAt)));
  const page = pages[open];
  const pageId = useId();
  return (
    <fieldset className="group panel-group set-panel">
      <legend>{title}</legend>
      <div className="set-columns">
        <div className="set-side">
          <div className="set-rail" role="tablist" aria-orientation="vertical">
            {pages.map(({ id, title: name }, index) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={index === open}
                aria-controls={pageId}
                className="set-tab"
                // The controller goes from section to section from anywhere.
                data-pad-key={index === open - 1 ? "LB" : index === open + 1 ? "RB" : undefined}
                onClick={() => setOpen(index)}
              >
                <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                  <path d={SECTION_ICONS[id]} />
                </svg>
                <span>{name}</span>
              </button>
            ))}
          </div>
          {railFoot}
        </div>
        {/* A new page starts from its top. */}
        <div key={page?.id} id={pageId} className="set-page" data-page={page?.id} role="tabpanel" aria-label={page?.title}>
          {page?.content}
        </div>
      </div>
      <div className="panel-buttons set-buttons">
        <span className="set-changed" role="status">
          {changed && tr("Unsaved changes")}
        </span>
        <span className="panel-stretch" />
        {children}
      </div>
    </fieldset>
  );
}

interface RowProps {
  title: string;
  /** What it does, or why it cannot be changed now. */
  hint?: string;
  /** The hint says something to notice: a protection that is off, or what is
   *  wrong here. */
  tone?: HintTone;
  /** The control on the right. */
  children?: ReactNode;
}

export type HintTone = "warning" | "problem";

function Hint({ text, tone }: { text: string; tone?: HintTone }) {
  return (
    <span className={`set-hint ${tone ?? ""}`} role={tone === "problem" ? "alert" : undefined}>
      {text}
    </span>
  );
}

/** One option: what it is on the left, its control on the right. */
export function SettingRow({ title, hint, tone, below, children }: RowProps & { below?: ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-words">
        <span className="set-title">{title}</span>
        {hint && <Hint text={hint} tone={tone} />}
      </div>
      {children}
      {below && <div className="set-below">{below}</div>}
    </div>
  );
}

/** An option that is on or off: the whole row is its switch. `children` (a
 *  number) is there only while it is on. */
export function SwitchRow({
  title,
  hint,
  tone,
  checked,
  disabled,
  onChange,
  children,
}: RowProps & { checked: boolean; disabled?: boolean; onChange: (checked: boolean) => void }) {
  const id = useId();
  return (
    <label className={`set-row set-switch-row ${disabled ? "disabled" : ""}`} htmlFor={id}>
      <span className="set-words">
        <span className="set-title">{title}</span>
        {hint && <Hint text={hint} tone={tone} />}
      </span>
      {checked && children}
      <input
        id={id}
        type="checkbox"
        role="switch"
        className="set-switch"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}
