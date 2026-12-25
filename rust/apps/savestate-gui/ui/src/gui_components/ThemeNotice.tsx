// ThemeNotice.tsx — the way back from a theme whose texts cannot be read: a
// line at the bottom of the window in the plain colors of its side. It is
// there also at the next start.

import { tr } from "../common/i18n";
import { useSafeSide } from "../common/theme";

/** `back`: the name of the theme the button goes back to. */
export function ThemeNotice({ back, onBack }: { back: string; onBack: () => void }) {
  const side = useSafeSide();
  if (!side) return null;
  return (
    <div className="theme-notice safe-part" data-theme={side} role="alert">
      <span className="set-words">{tr("The text of this theme is hard to read.")}</span>
      <button type="button" className="panel-button" onClick={onBack}>
        {tr("Go back to {0}", back)}
      </button>
    </div>
  );
}
