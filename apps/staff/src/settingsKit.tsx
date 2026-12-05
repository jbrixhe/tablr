import { useState, type ReactNode } from "react";
import { ApiError } from "./api";
import type { Words } from "./i18n";

/** The settings screens' shared pieces. */

export const input =
  "h-11 rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-60";

export type Gate = { locked: boolean; lapsed: () => void };

/** A change not yet saved, kept across the trip to confirm who one is. */
const DRAFT = "tablr.draft.";
export function takeDraft<T>(key: string): T | null {
  const raw = sessionStorage.getItem(DRAFT + key);
  sessionStorage.removeItem(DRAFT + key);
  return raw ? (JSON.parse(raw) as T) : null;
}
function keepDraft(key: string, value: unknown) {
  sessionStorage.setItem(DRAFT + key, JSON.stringify(value));
}

/** Saves, or says why not; a lapsed confirmation keeps the draft. */
export function useSave(w: Words, gate: Gate, draftKey: string) {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(
    null,
  );
  const save = async <T,>(draft: unknown, action: () => Promise<T>) => {
    setBusy(true);
    setMessage(null);
    try {
      const result = await action();
      setMessage({ ok: true, text: w.saved });
      return result;
    } catch (e) {
      if (e instanceof ApiError && e.code === "confirmation_required") {
        keepDraft(draftKey, draft);
        gate.lapsed();
      } else if (e instanceof ApiError && e.code === "affects_bookings") {
        setMessage({ ok: false, text: w.scheduleAffects });
      } else {
        setMessage({
          ok: false,
          text: e instanceof ApiError ? e.message : w.error,
        });
      }
      return null;
    } finally {
      setBusy(false);
    }
  };
  const note = message && (
    <p
      role={message.ok ? "status" : "alert"}
      className={
        message.ok
          ? "text-sm text-emerald-700"
          : "rounded-lg bg-destructive/10 p-3 text-sm text-destructive"
      }
    >
      {message.text}
    </p>
  );
  return { busy, save, note };
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="py-3">
      <p className="mb-1 font-medium">{label}</p>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
      {hint && <p className="mt-1 text-sm text-muted-foreground">{hint}</p>}
    </div>
  );
}

/** One text in each of the Restaurant's languages; the first is required. */
export function TranslatedInput({
  label,
  value,
  languages,
  disabled,
  long,
  required,
  onChange,
}: {
  label: string;
  value: Record<string, string>;
  languages: string[];
  disabled: boolean;
  long?: boolean;
  required?: boolean;
  onChange: (v: Record<string, string>) => void;
}) {
  return (
    <div className="flex flex-wrap gap-3">
      {languages.map((l, i) => {
        const props = {
          className: `${input} w-full ${long ? "h-24 py-2" : ""}`,
          value: value[l] ?? "",
          required: required && i === 0,
          disabled,
          onChange: (e: { target: { value: string } }) =>
            onChange({ ...value, [l]: e.target.value }),
        };
        return (
          <label key={l} className="block min-w-48 flex-1">
            <span className="mb-1 block text-sm font-medium">
              {label} ({l.toUpperCase()})
            </span>
            {long ? <textarea {...props} /> : <input {...props} />}
          </label>
        );
      })}
    </div>
  );
}

/** A text with its empty languages left out. */
export function trimmed(t: Record<string, string>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(t)
      .map(([k, v]) => [k, v.trim()])
      .filter(([, v]) => v),
  );
}
