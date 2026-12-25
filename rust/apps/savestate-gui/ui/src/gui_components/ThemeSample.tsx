// ThemeSample.tsx — in the editor of the themes: the pieces of the program,
// with the colors being chosen. The color under the pointer is marked where
// it is used; a click on a piece opens its color.

import type { ReactNode } from "react";
import { formatAge } from "../common/format";
import { tr } from "../common/i18n";
import type { EditedColor } from "./ColorField";
import { Icon, ManageBackupsIcon } from "./svg_icons";

/** As the Home says it. */
function daysAgo(days: number): string {
  const now = new Date();
  const then = new Date(now.getFullYear(), now.getMonth(), now.getDate() - days, 12);
  return formatAge(`${then.getFullYear()}-${String(then.getMonth() + 1).padStart(2, "0")}-${String(then.getDate()).padStart(2, "0")}T12:00:00`, now.getTime());
}

interface Props {
  /** The color to mark. */
  marked: EditedColor | null;
  onPick: (name: EditedColor) => void;
  dark: boolean;
}

export function ThemeSample({ marked, onPick, dark }: Props) {
  /** A piece and its colors: the first is the one a click opens. */
  const piece = (className: string, uses: EditedColor[], content?: ReactNode) => (
    <span className={`${className} ${marked && uses.includes(marked) ? "marked" : ""}`} data-uses={uses[0]}>
      {content}
    </span>
  );
  const row = (name: string, when: string, selected = false) =>
    piece(
      `sample-row ${selected ? "selected" : ""}`,
      selected ? ["accent", "glow"] : ["field"],
      <>
        <Icon name={selected ? "star" : "emptyStar"} size={14} />
        {piece("sample-name", ["text"], name)}
        {piece("sample-when", ["mutedText"], when)}
      </>,
    );
  return (
    <div
      className="theme-sample"
      role="img"
      aria-label={tr("How the theme looks")}
      onClick={(event) => {
        const used = (event.target as Element).closest<HTMLElement>("[data-uses]")?.dataset.uses;
        if (used) onPick(used as EditedColor);
      }}
    >
      {piece(
        "sample-window",
        ["window"],
        <>
          {piece(
            "sample-bar",
            ["bar"],
            <>
              <b>SaveState</b>
              <Icon name="controller" size={16} />
              <Icon name={dark ? "sun" : "moon"} size={14} />
              <Icon name="settings" size={16} />
            </>,
          )}
          <span className="sample-body">
            {piece(
              "sample-list",
              ["line", "field"],
              <>
                {row("Hollow Lantern", daysAgo(3))}
                {row("Pixel Knights", daysAgo(5), true)}
                {row("Lunar Farm", daysAgo(6))}
              </>,
            )}
            <span className="sample-buttons">
              {piece("sample-button info", ["info", "button", "border"], <><Icon name="backup" size={16} />{tr("Backup")}</>)}
              {piece("sample-button ok", ["ok", "button", "border"], <><Icon name="restore" size={16} />{tr("Restore")}</>)}
              {piece("sample-button", ["button", "border", "text"], <ManageBackupsIcon size={16} />)}
            </span>
            {piece("sample-field", ["border", "field"], piece("", ["mutedText"], tr("Type to search profiles...")))}
            {piece(
              "sample-message",
              ["surface", "border"],
              <>
                {piece("sample-words", ["text"], tr("Delete the oldest backup?"))}
                {piece("sample-warning", ["warning"], tr("What needs your attention."))}
                <span className="sample-answers">
                  {piece("sample-button save", ["ok"], tr("Save"))}
                  {piece("sample-button delete", ["danger"], tr("Delete"))}
                </span>
              </>,
            )}
          </span>
          {piece("sample-status", ["line"], piece("", ["mutedText"], tr("Settings saved.")))}
        </>,
      )}
    </div>
  );
}
