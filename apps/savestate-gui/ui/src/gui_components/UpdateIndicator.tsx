// UpdateIndicator.tsx — the small mark next to the title (3.x
// gui_components/update_indicator.py): green = a new version, a ring while
// it downloads, amber = ready to install, red = error. It blinks for six
// seconds the first time a new version is found, once per session.

import { useState } from "react";
import type { UpdateState } from "../api/types";
import { indicatorMark, indicatorTooltip, percent } from "../common/updates";

/** Kept when the mark goes and comes back. */
let hasBlinked = false;

const RADIUS = 5;
const AROUND = 2 * Math.PI * RADIUS;

export function UpdateIndicator({ update, onClick }: { update: UpdateState; onClick: () => void }) {
  const [blinks, setBlinks] = useState(!hasBlinked);
  const mark = indicatorMark(update);
  if (!mark) return null;
  const tooltip = indicatorTooltip(mark);
  const done = update.state === "downloading" ? percent(update.done, update.total) : null;
  return (
    <button type="button" className={`update-indicator ${mark}`} title={tooltip} aria-label={tooltip} onClick={onClick}>
      {mark === "downloading" ? (
        <svg width={14} height={14} viewBox="0 0 14 14" className={done ? undefined : "turning"} aria-hidden="true">
          <circle cx={7} cy={7} r={RADIUS} className="update-ring" />
          <circle
            cx={7}
            cy={7}
            r={RADIUS}
            className="update-arc"
            strokeDasharray={`${((done || 25) / 100) * AROUND} ${AROUND}`}
            transform="rotate(-90 7 7)"
          />
        </svg>
      ) : (
        <span
          className={`update-dot ${mark === "available" && blinks ? "blinks" : ""}`}
          onAnimationStart={() => {
            hasBlinked = true;
          }}
          onAnimationEnd={() => setBlinks(false)}
        />
      )}
    </button>
  );
}
