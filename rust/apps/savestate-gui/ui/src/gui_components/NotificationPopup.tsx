// NotificationPopup.tsx — the notification card (3.x NotificationPopup in
// gui/gui_utils.py): app name, game icon, title with a success or error
// mark, message, and the cloud line of an automatic backup. A click
// anywhere closes it; otherwise it closes itself. The pointer on it stops
// the time, which starts again when the pointer leaves.

import { useEffect, useRef, useState } from "react";
import saveStateIcon from "@icons/SaveStateIconBK.ico";
import appIcon from "../../../icons/icon.png";
import type { ToastContent, ToastGame } from "../api/types";
import { cloudText, noticeText } from "../common/notices";
import { Icon } from "./svg_icons";
import "./NotificationPopup.css";

/** After the upload ends its result stays readable this long (as 3.x). */
const AFTER_CLOUD_MS = 4000;
const GAME_ICON = 42;

const CLOUD_ICONS = { uploading: "cloud", synced: "cloudSync", failed: "cloudDesync" } as const;

interface Props {
  content: ToastContent;
  iconUrl: (game: ToastGame, size: number) => string;
  onClose: () => void;
}

export function NotificationPopup({ content, iconUrl, onClose }: Props) {
  const { ok, title, message } = noticeText(content);
  const { cloud, durationMs } = content;
  const cloudState = cloud?.state ?? null;
  const [hover, setHover] = useState(false);
  const [noIcon, setNoIcon] = useState(false);
  /** When the notification closes, in `performance.now()` time. */
  const end = useRef<number | null>(null);
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });

  useEffect(() => {
    if (hover) {
      end.current = null;
      return;
    }
    const now = performance.now();
    end.current ??= now + durationMs;
    if (cloudState === "synced" || cloudState === "failed") end.current = Math.max(end.current, now + AFTER_CLOUD_MS);
    const timer = setTimeout(() => close.current(), end.current - now);
    return () => clearTimeout(timer);
  }, [hover, cloudState, durationMs]);

  // Without a game icon a good result shows the SaveState disk, as 3.x.
  const picture = content.game && !noIcon ? iconUrl(content.game, GAME_ICON) : ok ? saveStateIcon : null;
  return (
    <div
      className="notification-card"
      onMouseDown={() => onClose()}
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
    >
      <div className="notification-header">
        <img src={appIcon} width={20} height={20} alt="" />
        <span className="notification-app">SaveState</span>
        <span className="notification-close">✕</span>
      </div>
      <div className="notification-content">
        {picture && (
          <img
            className="notification-game"
            src={picture}
            width={GAME_ICON}
            height={GAME_ICON}
            alt=""
            onError={() => setNoIcon(true)}
          />
        )}
        <div className="notification-text">
          <div className="notification-title-row">
            {ok !== null && <Icon name={ok ? "notifySuccess" : "notifyError"} size={20} />}
            <span className="notification-title">{title}</span>
          </div>
          {message && <div className="notification-message">{message}</div>}
          {cloud && (
            <div className={`notification-cloud ${cloud.state}`}>
              <Icon name={CLOUD_ICONS[cloud.state]} size={18} />
              <span>{cloudText(cloud)}</span>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
