// EmptyStateWidget.tsx — shown in place of the table when there are no
// profiles (gui_components/empty_state_widget.py). Drag and drop of games
// comes with the profile editor; for now the text only.

import { tr } from "../common/i18n";

export function EmptyStateWidget() {
  return (
    <div className="empty-state">
      <div className="empty-box">
        <div className="empty-arrow">⬇</div>
        <div className="empty-title">{tr("Drop your first game here")}</div>
        <div className="empty-hint">{tr("💡 Tip: You can also drag emulator/game shortcuts!")}</div>
      </div>
    </div>
  );
}
