// Dialog.tsx — dialogs drawn inside the main window over a dimmed backdrop
// (decision 1 in 08-ui-ux.md §20): no extra OS window, no focus problems.
// MessageBox is the QMessageBox of 3.x: icon, text, buttons; Esc = the
// "reject" button, Enter = the default button.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { tr } from "../common/i18n";
import { useLayer } from "../controller/layers";
import { CloseGlyph } from "../gui_components/svg_icons";

interface DialogProps {
  title: string;
  onClose: () => void;
  minWidth?: number;
  width?: number;
  height?: number;
  children: ReactNode;
  className?: string;
  /** Esc with something smaller to close first (a search box): true = done, the dialog stays. */
  onEscape?: () => boolean;
  /** A character typed outside the fields: starts the search of a list. */
  onType?: (character: string) => void;
}

/** The open dialogs, the top one last: only it answers to Esc. */
const open: symbol[] = [];

/** A plain character typed on the dialog itself, not in one of its fields. */
function typedCharacter(event: KeyboardEvent): boolean {
  if (event.ctrlKey || event.metaKey || event.altKey || event.key.length !== 1 || event.key === " ") return false;
  const target = event.target;
  return !(target instanceof HTMLElement && target.closest("input:not([type=checkbox]), select, textarea"));
}

export function Dialog({ title, onClose, minWidth, width, height, children, className, onEscape, onType }: DialogProps) {
  const box = useRef<HTMLDivElement>(null);
  useLayer(box);
  // The latest handlers, so the effect below runs only once: running it at
  // each render (onClose is often a new arrow) moved the focus off the text
  // field while typing.
  const latest = useRef({ onClose, onEscape, onType });
  useEffect(() => {
    latest.current = { onClose, onEscape, onType };
  });
  useEffect(() => {
    const me = Symbol("dialog");
    open.push(me);
    const onKey = (event: KeyboardEvent) => {
      if (open.at(-1) !== me) return;
      if (event.key === "Escape") {
        // Not the dialog below, which becomes the top one now.
        event.stopImmediatePropagation();
        if (!latest.current.onEscape?.()) latest.current.onClose();
      } else if (latest.current.onType && typedCharacter(event)) {
        event.preventDefault();
        latest.current.onType(event.key);
      }
    };
    window.addEventListener("keydown", onKey, true);
    // A field with autoFocus keeps it.
    if (!box.current?.contains(document.activeElement)) box.current?.focus();
    return () => {
      open.splice(open.indexOf(me), 1);
      window.removeEventListener("keydown", onKey, true);
    };
  }, []);
  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        ref={box}
        className={`dialog ${className ?? ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        style={{ minWidth, width, height }}
      >
        <div className="dialog-title">
          <span>{title}</span>
          <button type="button" className="dialog-close" onClick={onClose} aria-label={tr("Close")}>
            <CloseGlyph size={12} />
          </button>
        </div>
        <div className="dialog-body">{children}</div>
      </div>
    </div>
  );
}

export type MessageIcon = "information" | "warning" | "critical" | "question";

export interface MessageButton {
  id: string;
  label: string;
  /** Pressing Esc or the close button answers this one. */
  reject?: boolean;
  /** Enter answers this one. */
  isDefault?: boolean;
}

export interface MessageOptions {
  title: string;
  text: string;
  icon?: MessageIcon;
  buttons?: MessageButton[];
  /** The text holds <b> and <br> of our own translations (never user data). */
  rich?: boolean;
}

function okButtons(): MessageButton[] {
  return [{ id: "ok", label: tr("OK"), reject: true, isDefault: true }];
}

export function yesNo(defaultYes: boolean): MessageButton[] {
  return [
    { id: "yes", label: tr("Yes"), isDefault: defaultYes },
    { id: "no", label: tr("No"), reject: true, isDefault: !defaultYes },
  ];
}

const ICON_TEXT: Record<MessageIcon, string> = {
  information: "i",
  warning: "!",
  critical: "×",
  question: "?",
};

/** Buttons that confirm (3.x `_DialogConfirmButtonStyler`: Yes, OK). */
const CONFIRM_IDS = new Set(["yes", "ok"]);

/** Confirm buttons are green (Matteo's rule, 08-ui-ux.md §2.6). */
function buttonClass(button: MessageButton): string | undefined {
  const classes = [CONFIRM_IDS.has(button.id) && "save-button", button.isDefault && "default"].filter(Boolean);
  return classes.length ? classes.join(" ") : undefined;
}

function MessageBox({ options, answer }: { options: MessageOptions; answer: (id: string | null) => void }) {
  const buttons = options.buttons ?? okButtons();
  const reject = buttons.find((button) => button.reject)?.id ?? null;
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    first.current?.focus();
  }, []);
  return (
    <Dialog title={options.title} onClose={() => answer(reject)} minWidth={320} className="message-box">
      <div className="message-content">
        {options.icon && <div className={`message-icon message-icon-${options.icon}`}>{ICON_TEXT[options.icon]}</div>}
        {options.rich ? (
          <div className="message-text" dangerouslySetInnerHTML={{ __html: options.text }} />
        ) : (
          <div className="message-text">{options.text}</div>
        )}
      </div>
      <div className="dialog-buttons">
        {buttons.map((button) => (
          <button
            key={button.id}
            type="button"
            ref={button.isDefault ? first : undefined}
            className={buttonClass(button)}
            data-pad-reject={button.reject || undefined}
            onClick={() => answer(button.id)}
          >
            {button.label}
          </button>
        ))}
      </div>
    </Dialog>
  );
}

/** One message box at a time; `show` resolves with the id of the button pressed. */
export function useMessageBox(): [ReactNode, (options: MessageOptions) => Promise<string | null>] {
  const [current, setCurrent] = useState<{ options: MessageOptions; resolve: (id: string | null) => void } | null>(
    null,
  );
  const show = useCallback(
    (options: MessageOptions) => new Promise<string | null>((resolve) => setCurrent({ options, resolve })),
    [],
  );
  const element = current ? (
    <MessageBox
      options={current.options}
      answer={(id) => {
        setCurrent(null);
        current.resolve(id);
      }}
    />
  ) : null;
  return [element, show];
}
