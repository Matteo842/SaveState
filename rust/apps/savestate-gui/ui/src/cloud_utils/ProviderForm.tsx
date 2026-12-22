// ProviderForm.tsx — what the four provider dialogs share (3.x
// *_config_dialog.py): the frame, "Test Connection" with its answer, Cancel
// and Save. A password is only sent, never received: the forms learn that
// one is saved, not what it is.

import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ProviderSetup } from "../api/types";
import { plainText } from "../common/format";
import { tr } from "../common/i18n";
import { Dialog, type MessageOptions } from "../dialogs/Dialog";
import { cloudError } from "./cloudMessages";

/** What every provider dialog gets. */
export interface ConfigDialogProps<Setup> {
  service: Service;
  initial: Setup;
  ask: (options: MessageOptions) => Promise<string | null>;
  onSaved: (setup: ProviderSetup) => void;
  onClose: () => void;
}

interface Props {
  title: string;
  width: number;
  setup: ProviderSetup;
  /** A sentence when a needed field is empty. */
  missing: () => string | null;
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  onSaved: (setup: ProviderSetup) => void;
  onClose: () => void;
  children: ReactNode;
}

interface TestState {
  /** The values that were tested: the answer goes away when they change. */
  setup: string;
  result: "running" | "ok" | "failed";
  text: string;
}

export function ProviderForm({ title, width, setup, missing, service, ask, onSaved, onClose, children }: Props) {
  const [test, setTest] = useState<TestState | null>(null);
  const [saving, setSaving] = useState(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const values = JSON.stringify(setup);
  const shown = test?.setup === values ? test : null;

  const complete = async () => {
    const text = missing();
    if (text === null) return true;
    await ask({ title: tr("Missing Information"), text, icon: "warning" });
    return false;
  };

  const run = async () => {
    if (!(await complete())) return;
    setTest({ setup: values, result: "running", text: tr("Testing connection...") });
    let answer: TestState;
    try {
      await service.cloudTest(setup);
      answer = { setup: values, result: "ok", text: tr("✓ Connection successful!") };
    } catch (error) {
      const text = plainText(cloudError(setup.kind, asErrorView(error)));
      answer = { setup: values, result: "failed", text: `✗ ${text}` };
    }
    // An older test does not write over a newer one.
    if (live.current) setTest((current) => (current?.setup === values ? answer : current));
  };

  const save = async () => {
    if (!(await complete())) return;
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
    <Dialog title={title} onClose={onClose} width={width} className="cloud-dialog">
      <div className="cloud-form">{children}</div>
      <div className="cloud-test">
        <button type="button" disabled={shown?.result === "running"} onClick={() => void run()}>
          {tr("Test Connection")}
        </button>
        <span className={`cloud-test-text ${shown?.result ?? ""}`} role="status">
          {shown?.text}
        </span>
      </div>
      <div className="dialog-buttons">
        <button type="button" onClick={onClose}>
          {tr("Cancel")}
        </button>
        <button type="button" className="save-button" disabled={saving} onClick={() => void save()}>
          {tr("Save")}
        </button>
      </div>
    </Dialog>
  );
}

/** A box of the form with its title. */
export function FormBox({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="group sub-group">
      <legend>{title}</legend>
      <div className="cloud-box">{children}</div>
    </fieldset>
  );
}

export function FormCheck({
  label,
  tooltip,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  tooltip?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="check-row" title={tooltip}>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(event) => onChange(event.target.checked)} />
      {label}
    </label>
  );
}

export function PasswordInput({
  value,
  placeholder,
  onChange,
}: {
  value: string;
  placeholder: string;
  onChange: (value: string) => void;
}) {
  return (
    <input
      type="password"
      className="text-input"
      autoComplete="new-password"
      value={value}
      placeholder={placeholder}
      title={placeholder === tr("Password saved") ? tr("Saved password will be used if left blank") : undefined}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}

/** The saved password belongs to the saved server and user: with others the
 *  service asks for it again, so the form does not promise it. */
export function passwordHint(saved: boolean, sameServer: boolean, otherwise: string): string {
  return saved && sameServer ? tr("Password saved") : otherwise;
}
