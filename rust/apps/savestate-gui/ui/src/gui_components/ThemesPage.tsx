// ThemesPage.tsx — the section "Themes" of the settings: one card for each
// theme, with a small window drawn in its real colors. A click shows it at
// once on the whole program; Save keeps it (SettingsDialog.tsx).

import type { CSSProperties } from "react";
import { tr } from "../common/i18n";
import { findTheme, type ThemeChoice, THEMES } from "../common/theme";
import { variablesOf } from "../common/themeColors";
import type { Theme } from "../common/themeFile";
import { Icon, IconStyleContext, ManageBackupsIcon } from "./svg_icons";

/** Dark and Light are words, the name of the others is a name. */
export function themeName({ id, name }: Theme): string {
  if (id === "dark") return tr("Dark");
  return id === "light" ? tr("Light") : name;
}

/** The Home in small: its variables are those of the theme, whatever the
 *  window has now. */
function Preview({ theme }: { theme: Theme }) {
  return (
    <IconStyleContext value={theme.icons}>
      <span
        className="mini"
        data-theme={theme.base}
        data-glow={theme.colors.glow && ""}
        style={variablesOf(theme) as CSSProperties}
        aria-hidden="true"
      >
        <span className="mini-bar">
          <i className="mini-word title" />
          <span className="mini-space" />
          <Icon name="controller" size={11} />
          <Icon name={theme.base === "dark" ? "sun" : "moon"} size={10} />
          <Icon name="settings" size={11} />
        </span>
        <span className="mini-list">
          {[58, 44, 66].map((width, index) => (
            <span key={width} className={`mini-row ${index === 1 ? "selected" : ""}`}>
              <Icon name={index === 2 ? "emptyStar" : "star"} size={10} />
              <i className="mini-word" style={{ width }} />
              <span className="mini-space" />
              <i className="mini-word quiet" style={{ width: 30 }} />
            </span>
          ))}
        </span>
        <span className="mini-buttons">
          <span className="mini-button backup-button">
            <Icon name="backup" size={13} />
            <i className="mini-word" />
          </span>
          <span className="mini-button restore-button">
            <Icon name="restore" size={13} />
            <i className="mini-word" />
          </span>
          <span className="mini-button manage-button">
            <ManageBackupsIcon size={13} />
            <i className="mini-word" />
          </span>
        </span>
      </span>
    </IconStyleContext>
  );
}

interface Props {
  /** The themes of the two sides, as they will be after Save. */
  choice: ThemeChoice;
  /** The one on screen. */
  current: Theme;
  onChoose: (theme: Theme) => void;
}

export function ThemesPage({ choice, current, onChoose }: Props) {
  const sides = { ...choice, [current.base]: current.id };
  return (
    <>
      <p className="set-hint theme-hint">
        {tr(
          "The sun and moon button at the top switches between {0} and {1}.",
          themeName(findTheme(sides.dark, "dark")),
          themeName(findTheme(sides.light, "light")),
        )}
      </p>
      <div className="theme-cards" role="radiogroup" aria-label={tr("Themes")}>
        {THEMES.map((theme) => (
          <button
            key={theme.id}
            type="button"
            role="radio"
            aria-checked={theme.id === current.id}
            className="theme-card"
            onClick={() => onChoose(theme)}
          >
            <Preview theme={theme} />
            <span className="theme-name">{themeName(theme)}</span>
          </button>
        ))}
      </div>
    </>
  );
}
