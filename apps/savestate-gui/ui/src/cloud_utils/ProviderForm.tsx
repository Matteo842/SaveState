// ProviderForm.tsx — what the windows of the services share (network
// folder, FTP, WebDAV, Git, RomM): the frame, "Test Connection" with its answer,
// Save and Cancel, and the fields. Same rows as the settings
// (SettingsPages.tsx), decision 22 in 08-ui-ux.md. The window keeps its
// height: the rows scroll, the answer of the test has its own place.
//
// A password is only sent, never received: the windows learn that one is
// saved, not what it is.

import { createContext, type ReactNode, use, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ProviderSetup } from "../api/types";
import { fieldName, plainText } from "../common/format";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { Dialog, type MessageOptions } from "../dialogs/Dialog";
import { type HintTone, SettingRow } from "../gui_components/SettingsPages";
import { LineIcon } from "../gui_components/lineIcons";
import { cloudError } from "./cloudMessages";
import { type MissingField, missingFields } from "./providerRules";

/** What every provider window gets. */
export interface ConfigDialogProps<Setup> {
  service: Service;
  initial: Setup;
  ask: (options: MessageOptions) => Promise<string | null>;
  onSaved: (setup: ProviderSetup) => void;
  onClose: () => void;
}

interface Props {
  title: string;
  height: number;
  setup: ProviderSetup;
  /** The saved values: the saved password is only for them. */
  saved: ProviderSetup;
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  onSaved: (setup: ProviderSetup) => void;
  onClose: () => void;
  children: ReactNode;
}

interface TestState {
  /** The values that were tested: the answer goes away when they change. */
  setup: string;
  result: "working" | "ok" | "failed";
  text: string;
}

/** The empty fields, only after Save or "Test Connection" asked for them. */
const Missing = createContext<MissingField[]>([]);

export function ProviderForm({ title, height, setup, saved, service, ask, onSaved, onClose, children }: Props) {
  const [test, setTest] = useState<TestState | null>(null);
  const [saving, setSaving] = useState(false);
  /** How many times something was missing: each time the first one gets the focus. */
  const [refused, setRefused] = useState(0);
  const rows = useRef<HTMLDivElement>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    if (refused > 0) rows.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus();
  }, [refused]);
  const values = JSON.stringify(setup);
  const shown = test?.setup === values ? test : null;
  const missing = missingFields(setup, saved);

  const complete = () => {
    if (missing.length === 0) return true;
    logLine("warning", `Missing in "${title}": ${missing.map((one) => one.text).join(" ")}`);
    setRefused(refused + 1);
    return false;
  };

  const run = async () => {
    if (!complete()) return;
    setTest({ setup: values, result: "working", text: tr("Testing connection...") });
    let answer: TestState;
    try {
      await service.cloudTest(setup);
      answer = { setup: values, result: "ok", text: tr("Connection successful") };
    } catch (error) {
      answer = { setup: values, result: "failed", text: plainText(cloudError(setup.kind, asErrorView(error))) };
    }
    // An older test does not write over a newer one.
    if (live.current) setTest((current) => (current?.setup === values ? answer : current));
  };

  const save = async () => {
    if (!complete()) return;
    setSaving(true);
    try {
      await service.cloudSaveSetup(setup);
    } catch (error) {
      if (!live.current) return;
      setSaving(false);
      await ask({ title: tr("Save Error"), text: cloudError(setup.kind, asErrorView(error)), rich: true, icon: "warning" });
      return;
    }
    if (live.current) onSaved(setup);
  };

  return (
    <Dialog title={title} onClose={onClose} width={600} height={height} className="cloud-dialog provider-dialog">
      <div ref={rows} className="set-page cloud-form">
        <Missing value={refused > 0 ? missing : []}>{children}</Missing>
      </div>
      <div className={`cloud-test ${shown?.result ?? ""}`}>
        {shown && <LineIcon name={shown.result} size={18} />}
        <span className="cloud-test-text" role="status">
          {shown?.text ?? tr("The test tries these values without saving them.")}
        </span>
      </div>
      <div className="dialog-buttons">
        <button type="button" className="cloud-test-button" disabled={shown?.result === "working"} onClick={() => void run()}>
          <LineIcon name="connect" />
          {tr("Test Connection")}
        </button>
        <button type="button" className="save-button" disabled={saving} onClick={() => void save()}>
          {tr("Save")}
        </button>
        <button type="button" onClick={onClose}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

interface FieldProps {
  /** Its name in the values: `missingFields` speaks of it. */
  field: string;
  /** Also a 3.x text with its ":". */
  title: string;
  hint?: string;
  tone?: HintTone;
  value: string;
  placeholder?: string;
  autoFocus?: boolean;
  /** An address or a path: it takes the whole line under its title. */
  wide?: boolean;
  password?: boolean;
  onChange: (value: string) => void;
  /** After the field, in the same line. */
  children?: ReactNode;
}

export function TextRow({ field, title, hint, tone, value, placeholder, autoFocus, wide, password, onChange, children }: FieldProps) {
  const problem = use(Missing).find((one) => one.field === field)?.text;
  const name = fieldName(title);
  const input = (
    <input
      type={password ? "password" : "text"}
      className="text-input"
      aria-label={name}
      aria-invalid={problem !== undefined}
      autoComplete={password ? "new-password" : "off"}
      spellCheck={false}
      autoFocus={autoFocus}
      value={value}
      placeholder={placeholder}
      onChange={(event) => onChange(event.target.value)}
    />
  );
  const line = (
    <>
      {input}
      {children}
    </>
  );
  return (
    <SettingRow title={name} hint={problem ?? hint} tone={problem ? "problem" : tone} below={wide && line}>
      {!wide && <span className="cloud-field">{line}</span>}
    </SettingRow>
  );
}

/** The password: whether one is saved, and where it is kept. */
export function PasswordRow({
  value,
  kept,
  hint,
  onChange,
}: {
  value: string | null | undefined;
  /** The saved one is still good for these values. */
  kept: boolean;
  hint?: string;
  onChange: (value: string) => void;
}) {
  return (
    <TextRow
      field="password"
      title={tr("Password:")}
      hint={kept ? tr("Saved password will be used if left blank") : (hint ?? tr("Kept in the password store of the system, never in a file."))}
      value={value ?? ""}
      placeholder={kept ? tr("Password saved") : ""}
      password
      onChange={onChange}
    />
  );
}

export function BrowseButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick}>
      <LineIcon name="folder" />
      {tr("Browse...")}
    </button>
  );
}

/** What most people never touch: closed, unless something there is unusual. */
export function AdvancedOptions({ startOpen, children }: { startOpen: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(startOpen);
  const pressed = useRef(false);
  const title = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // They open under the last row, often out of sight.
    if (open && pressed.current) title.current?.scrollIntoView({ block: "start" });
  }, [open]);
  return (
    <>
      <button
        ref={title}
        type="button"
        className="cloud-more"
        aria-expanded={open}
        onClick={() => {
          pressed.current = true;
          setOpen(!open);
        }}
      >
        <LineIcon name="more" size={14} />
        {tr("Advanced Options")}
      </button>
      {open && children}
    </>
  );
}
