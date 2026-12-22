// SpinBox.tsx — a number field with arrows (QSpinBox of 3.x).

import { useState } from "react";

/** A QSpinBox: whole numbers in [min, max]. Typing is free; the value is
 *  clamped when the field loses focus (as Qt does). */
export function SpinBox({
  value,
  min,
  max,
  onChange,
  className,
  suffix,
  disabled,
}: {
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  className?: string;
  /** Shown after the number (QSpinBox.setSuffix). */
  suffix?: string;
  disabled?: boolean;
}) {
  const [text, setText] = useState(String(value));
  // A new value from outside replaces the text (React "previous value" pattern).
  const [shown, setShown] = useState(value);
  if (shown !== value) {
    setShown(value);
    setText(String(value));
  }
  const clamp = (number: number) => Math.min(max, Math.max(min, Math.round(number)));
  const field = (
    <input
      type="number"
      className={`text-input spin-input ${suffix ? "" : (className ?? "")}`}
      disabled={disabled}
      min={min}
      max={max}
      value={text}
      onChange={(event) => {
        setText(event.target.value);
        const number = Number(event.target.value);
        if (event.target.value !== "" && Number.isFinite(number) && number >= min && number <= max) onChange(Math.round(number));
      }}
      onBlur={() => {
        const number = Number(text);
        const fixed = text === "" || !Number.isFinite(number) ? value : clamp(number);
        setText(String(fixed));
        if (fixed !== value) onChange(fixed);
      }}
    />
  );
  if (!suffix) return field;
  // The unit follows the digits, inside the field.
  return (
    <span className={`spin-with-suffix ${disabled ? "disabled" : ""} ${className ?? ""}`}>
      {field}
      <span className="spin-suffix" style={{ left: `calc(7px + ${text.length}ch)` }}>
        {suffix}
      </span>
    </span>
  );
}
