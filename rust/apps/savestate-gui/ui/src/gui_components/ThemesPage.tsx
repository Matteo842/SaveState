// ThemesPage.tsx — the section "Themes" of the settings: one card for each
// theme, with a small window drawn in its real colors. A click shows it at
// once on the whole program; Save keeps it (SettingsDialog.tsx). Under the
// cards, always in view, what can be done with the chosen one and how to have
// more: these work at once (dialogs/userThemes.ts, ThemeEditor.tsx).

import type { CSSProperties } from "react";
import { tr } from "../common/i18n";
import { findTheme, isOfUser, type ThemeChoice, themeName, THEMES, useUserThemes } from "../common/theme";
import { variablesOf } from "../common/themeColors";
import type { Theme } from "../common/themeFile";
import { Icon, IconStyleContext, ManageBackupsIcon, PlusGlyph } from "./svg_icons";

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

export interface ThemeActions {
  /** A copy of the chosen theme, in the editor. */
  create: () => void;
  importFiles: () => void;
  edit: () => void;
  exportFile: () => void;
  remove: () => void;
}

interface Props {
  /** The themes of the two sides, as they will be after Save. */
  choice: ThemeChoice;
  /** The one on screen. */
  current: Theme;
  /** It is the saved one. */
  inUse: boolean;
  onChoose: (theme: Theme) => void;
  actions: ThemeActions;
  /** One of the actions is at work. */
  busy: boolean;
}

/** The chosen card: one just imported or made can be far down. */
function bringInView(card: HTMLElement | null) {
  card?.scrollIntoView?.({ block: "nearest" });
}

export function ThemesPage({ choice, current, inUse, onChoose, actions, busy }: Props) {
  const themes = [...THEMES, ...useUserThemes()];
  const own = isOfUser(current);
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
        {themes.map((theme) => (
          <button
            key={theme.id}
            ref={theme.id === current.id ? bringInView : undefined}
            type="button"
            role="radio"
            aria-checked={theme.id === current.id}
            className="theme-card"
            onClick={() => onChoose(theme)}
          >
            <Preview theme={theme} />
            <span className="theme-name">
              <span className="theme-title">{themeName(theme)}</span>
              {theme.author && isOfUser(theme) && <span className="theme-author">{theme.author}</span>}
            </span>
          </button>
        ))}
      </div>
      <div className="theme-actions">
        <div className="theme-chosen">
          <div className="set-words">
            <span className="theme-title chosen">{themeName(current)}</span>
            <span className={`set-hint ${inUse ? "" : "warning"}`} role="status">
              {inUse ? tr("In use.") : tr("Only tried: press Save to keep it.")}
            </span>
          </div>
          {own && (
            <button type="button" className="panel-button" disabled={busy} onClick={actions.edit}>
              {tr("Edit...")}
            </button>
          )}
          <button type="button" className="panel-button" disabled={busy} onClick={actions.exportFile}>
            {tr("Export...")}
          </button>
          {own && (
            <button type="button" className="panel-button danger-button" disabled={busy} onClick={actions.remove}>
              {tr("Delete")}
            </button>
          )}
        </div>
        <div className="theme-more">
          <button type="button" className="panel-button" disabled={busy} onClick={actions.create}>
            <PlusGlyph size={11} />
            {tr("Create theme...")}
          </button>
          <button type="button" className="panel-button" disabled={busy} onClick={actions.importFiles}>
            {tr("Import...")}
          </button>
        </div>
      </div>
    </>
  );
}
