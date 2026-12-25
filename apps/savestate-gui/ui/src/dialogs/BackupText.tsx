// BackupText.tsx — one backup in the lists of Restore Backup and Manage
// Backups: the date and time, always whole, then the note of the user on the
// same line. The name is in the title of the window, not in every row.

import type { BackupRow } from "../api/types";
import { formatDateTime } from "../common/format";
import { Icon } from "../gui_components/svg_icons";

export function BackupText({ backup }: { backup: BackupRow }) {
  return (
    <>
      <span className="item-date">{formatDateTime(backup.time)}</span>
      {/* Also without a note: it takes the room up to the next column. */}
      <span className="item-note" title={backup.note ?? undefined}>
        {backup.note && (
          <>
            <Icon name="note" size={18} />
            <span className="item-text">{backup.note}</span>
          </>
        )}
      </span>
    </>
  );
}
