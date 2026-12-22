// CenteredIconButton.tsx — a button whose icon and text are centered
// together (gui_components/centered_icon_button.py in 3.x).

import type { ReactNode } from "react";

interface Props {
  icon?: ReactNode;
  text: string;
  className?: string;
  disabled?: boolean;
  /** Shown on hover; for a disabled button, why it is disabled. */
  tooltip?: string;
  onClick?: () => void;
  /** The action of the controller this button does, and the one it does
   *  while LT is held ("backup" is the button of "Backup": A). */
  padAction?: string;
  padGeneral?: string;
  children?: ReactNode;
}

export function CenteredIconButton({ icon, text, className, disabled, tooltip, onClick, padAction, padGeneral, children }: Props) {
  // A disabled <button> gets no hover events: the tooltip sits on a wrapper.
  return (
    <span className="button-slot" title={tooltip}>
      <button type="button" className={`centered-icon-button ${className ?? ""}`} disabled={disabled} onClick={onClick} data-pad-action={padAction} data-pad-general={padGeneral}>
        {icon && <span className="button-icon">{icon}</span>}
        <span className="button-text">{text}</span>
      </button>
      {children}
    </span>
  );
}
