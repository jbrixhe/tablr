import { useEffect, useState, type ReactNode } from "react";
import { Button } from "@tablr/ui/components/button";
import { ChevronLeft } from "lucide-react";
import {
  ApiError,
  changeDay,
  changeRules,
  confirmIdentity,
  rules as fetchRules,
  schedule as fetchSchedule,
  type BookingRules,
  type Schedule,
  type SeatingPlan,
} from "./api";
import { pick, type Language, type Words } from "./i18n";

const input =
  "h-11 rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-60";

export type Section = "rules" | "schedule";
const SECTIONS: Section[] = ["rules", "schedule"];

/**
 * A Manager's settings. Every change is a Sensitive Action: without a
 * recent confirmation the forms ask for one first; a change refused because
 * the confirmation lapsed meanwhile is kept, and offered again on return.
 */
export function Settings({
  restaurant,
  section,
  confirmed,
  lang,
  w,
  onSection,
  onBack,
}: {
  restaurant: string;
  section: Section;
  /** Confirmed recently: changes need no new confirmation yet. */
  confirmed: boolean;
  lang: Language;
  w: Words;
  onSection: (s: Section) => void;
  onBack: () => void;
}) {
  const [mustConfirm, setMustConfirm] = useState(!confirmed);
  const gate: Gate = {
    locked: mustConfirm,
    lapsed: () => setMustConfirm(true),
  };
  const label: Record<Section, string> = {
    rules: w.rulesTab,
    schedule: w.scheduleTab,
  };
  return (
    <div className="min-h-screen">
      <header className="sticky top-0 z-10 border-b border-border bg-background">
        <div className="mx-auto flex max-w-3xl items-center gap-2 px-4 py-3">
          <Button variant="ghost" className="-ml-2" onClick={onBack}>
            <ChevronLeft /> {w.backToDay}
          </Button>
          <h1 className="ml-auto text-lg font-semibold">{w.settings}</h1>
        </div>
        <nav
          aria-label={w.settings}
          className="mx-auto flex max-w-3xl gap-1 overflow-x-auto px-4 pb-3"
        >
          {SECTIONS.map((s) => (
            <Button
              key={s}
              variant={s === section ? "default" : "ghost"}
              aria-current={s === section ? "page" : undefined}
              onClick={() => onSection(s)}
            >
              {label[s]}
            </Button>
          ))}
        </nav>
      </header>
      <main className="mx-auto max-w-3xl px-4 py-6">
        {mustConfirm && (
          <div className="mb-6 flex flex-wrap items-center gap-3 rounded-xl bg-amber-50 p-4">
            <p className="flex-1 text-amber-900">{w.confirmFirst}</p>
            <Button onClick={() => confirmIdentity(lang)}>
              {w.confirmIdentity}
            </Button>
          </div>
        )}
        {section === "rules" && (
          <RulesForm restaurant={restaurant} gate={gate} w={w} />
        )}
        {section === "schedule" && (
          <WeeklySchedule
            restaurant={restaurant}
            gate={gate}
            lang={lang}
            w={w}
          />
        )}
      </main>
    </div>
  );
}

type Gate = { locked: boolean; lapsed: () => void };

/** A change not yet saved, kept across the trip to confirm who one is. */
const DRAFT = "tablr.draft.";
function takeDraft<T>(key: string): T | null {
  const raw = sessionStorage.getItem(DRAFT + key);
  sessionStorage.removeItem(DRAFT + key);
  return raw ? (JSON.parse(raw) as T) : null;
}
function keepDraft(key: string, value: unknown) {
  sessionStorage.setItem(DRAFT + key, JSON.stringify(value));
}

/** Saves, or says why not; a lapsed confirmation keeps the draft. */
function useSave(w: Words, gate: Gate, draftKey: string) {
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

function Field({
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

function RulesForm({
  restaurant,
  gate,
  w,
}: {
  restaurant: string;
  gate: Gate;
  w: Words;
}) {
  const [r, setR] = useState<BookingRules | null>(null);
  const [failed, setFailed] = useState(false);
  const { busy, save, note } = useSave(w, gate, "rules");

  useEffect(() => {
    let current = true;
    fetchRules(restaurant).then(
      (found) => current && setR(takeDraft<BookingRules>("rules") ?? found),
      () => current && setFailed(true),
    );
    return () => {
      current = false;
    };
  }, [restaurant]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!r) return <p className="text-muted-foreground">{w.loading}</p>;
  const set = (patch: Partial<BookingRules>) => setR({ ...r, ...patch });
  const number = (
    label: string,
    value: number,
    onChange: (n: number) => void,
    unit: string,
  ) => (
    <>
      <input
        type="number"
        aria-label={label}
        className={`${input} w-24`}
        value={value}
        disabled={gate.locked}
        min={0}
        onChange={(e) => onChange(Number(e.target.value))}
      />
      <span className="text-muted-foreground">{unit}</span>
    </>
  );
  const optional = (
    label: string,
    value: number | null,
    fallback: number,
    onChange: (n: number | null) => void,
    prefix: string | null,
    unit: string,
  ) => (
    <>
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          className="size-5"
          checked={value !== null}
          disabled={gate.locked}
          onChange={(e) => onChange(e.target.checked ? fallback : null)}
        />
        <span>{label}</span>
      </label>
      {value !== null && (
        <span className="flex items-center gap-2 pl-7">
          {prefix && <span className="text-muted-foreground">{prefix}</span>}
          {number(label, value, onChange, unit)}
        </span>
      )}
    </>
  );

  return (
    <form
      className="divide-y divide-border"
      onSubmit={async (e) => {
        e.preventDefault();
        const saved = await save(r, () => changeRules(restaurant, r));
        if (saved) setR(saved);
      }}
    >
      <Field label={w.bookingWindow}>
        {number(
          w.bookingWindow,
          r.booking_window_days,
          (n) => set({ booking_window_days: n }),
          w.bookingWindowUnit,
        )}
      </Field>
      <Field label={w.minimumNotice}>
        {number(
          w.minimumNotice,
          r.minimum_notice_minutes,
          (n) => set({ minimum_notice_minutes: n }),
          w.minimumNoticeUnit,
        )}
      </Field>
      <Field label={w.arrivalInterval}>
        <select
          aria-label={w.arrivalInterval}
          className={input}
          value={r.arrival_interval_minutes}
          disabled={gate.locked}
          onChange={(e) =>
            set({ arrival_interval_minutes: Number(e.target.value) })
          }
        >
          {[5, 10, 15, 20, 30, 60].map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </select>
        <span className="text-muted-foreground">{w.minutes}</span>
      </Field>
      <Field label={w.largestOnline} hint={w.largestOnlineHint}>
        {number(
          w.largestOnline,
          r.largest_online_party,
          (n) => set({ largest_online_party: n }),
          w.approvalUnit,
        )}
      </Field>
      <div className="flex flex-col gap-2 py-3">
        {optional(
          w.approval,
          r.approval_threshold,
          8,
          (n) => set({ approval_threshold: n }),
          w.approvalFrom,
          w.approvalUnit,
        )}
      </div>
      <div className="flex flex-col gap-2 py-3">
        {optional(
          w.changeCutoff,
          r.change_cutoff_minutes,
          120,
          (n) => set({ change_cutoff_minutes: n }),
          null,
          w.changeCutoffUnit,
        )}
      </div>
      <div className="flex flex-wrap items-center gap-3 pt-4">
        <Button type="submit" size="lg" disabled={busy || gate.locked}>
          {w.save}
        </Button>
        {note}
      </div>
    </form>
  );
}

type SeatingDraft = {
  name: Record<string, string>;
  starts: string;
  last_arrival: string;
  ends: string;
};

function WeeklySchedule({
  restaurant,
  gate,
  lang,
  w,
}: {
  restaurant: string;
  gate: Gate;
  lang: Language;
  w: Words;
}) {
  const [week, setWeek] = useState<Schedule | null>(null);
  const [failed, setFailed] = useState(false);
  const [editing, setEditing] = useState<{
    weekday: number;
    seatings: SeatingDraft[];
  } | null>(null);
  const { busy, save, note } = useSave(w, gate, "schedule");

  useEffect(() => {
    let current = true;
    fetchSchedule(restaurant).then(
      (found) => {
        if (!current) return;
        setWeek(found);
        setEditing(takeDraft("schedule"));
      },
      () => current && setFailed(true),
    );
    return () => {
      current = false;
    };
  }, [restaurant]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!week) return <p className="text-muted-foreground">{w.loading}</p>;
  const times = (s: SeatingPlan) => `${s.starts}–${s.ends}`;

  if (editing) {
    const { weekday, seatings } = editing;
    const update = (i: number, patch: Partial<SeatingDraft>) =>
      setEditing({
        weekday,
        seatings: seatings.map((s, j) => (j === i ? { ...s, ...patch } : s)),
      });
    return (
      <form
        aria-label={w.weekday(weekday)}
        onSubmit={async (e) => {
          e.preventDefault();
          const saved = await save(editing, () =>
            changeDay(
              restaurant,
              weekday,
              seatings.map((s) => ({
                name: Object.fromEntries(
                  Object.entries(s.name)
                    .map(([k, v]) => [k, v.trim()])
                    .filter(([, v]) => v),
                ),
                starts: s.starts,
                last_arrival: s.last_arrival || null,
                ends: s.ends,
              })),
            ),
          );
          if (saved) {
            setWeek(saved);
            setEditing(null);
          }
        }}
      >
        <Button
          type="button"
          variant="ghost"
          className="-ml-2 mb-2"
          onClick={() => setEditing(null)}
        >
          <ChevronLeft /> {w.back}
        </Button>
        <h2 className="mb-4 text-lg font-semibold first-letter:uppercase">
          {w.weekday(weekday)}
        </h2>
        {seatings.length === 0 && (
          <p className="mb-4 text-muted-foreground">{w.closedDay}</p>
        )}
        <ul className="space-y-4">
          {seatings.map((s, i) => (
            <li
              key={i}
              aria-label={`${w.seatingName} ${i + 1}`}
              className="rounded-xl border border-border p-4"
            >
              <div className="flex flex-wrap gap-3">
                {week.languages.map((l) => (
                  <label key={l} className="block min-w-40 flex-1">
                    <span className="mb-1 block text-sm font-medium">
                      {w.seatingName} ({l.toUpperCase()})
                    </span>
                    <input
                      className={`${input} w-full`}
                      value={s.name[l] ?? ""}
                      required={l === week.languages[0]}
                      disabled={gate.locked}
                      onChange={(e) =>
                        update(i, { name: { ...s.name, [l]: e.target.value } })
                      }
                    />
                  </label>
                ))}
              </div>
              <div className="mt-3 flex flex-wrap items-end gap-3">
                {(
                  [
                    ["starts", w.starts, true],
                    ["last_arrival", w.lastArrival, false],
                    ["ends", w.ends, true],
                  ] as const
                ).map(([key, label, required]) => (
                  <label key={key} className="block">
                    <span className="mb-1 block text-sm font-medium">
                      {label}
                    </span>
                    <input
                      type="time"
                      className={input}
                      value={s[key]}
                      required={required}
                      disabled={gate.locked}
                      onChange={(e) => update(i, { [key]: e.target.value })}
                    />
                  </label>
                ))}
                <Button
                  type="button"
                  variant="ghost"
                  className="text-destructive"
                  disabled={gate.locked}
                  onClick={() =>
                    setEditing({
                      weekday,
                      seatings: seatings.filter((_, j) => j !== i),
                    })
                  }
                >
                  {w.removeSeating}
                </Button>
              </div>
              <p className="mt-1 text-sm text-muted-foreground">
                {w.lastArrivalHint}
              </p>
            </li>
          ))}
        </ul>
        <div className="mt-4 flex flex-wrap items-center gap-3">
          <Button
            type="button"
            variant="outline"
            size="lg"
            disabled={gate.locked}
            onClick={() =>
              setEditing({
                weekday,
                seatings: [
                  ...seatings,
                  {
                    name: {},
                    starts: "19:00",
                    last_arrival: "",
                    ends: "23:00",
                  },
                ],
              })
            }
          >
            {w.addSeating}
          </Button>
          <Button type="submit" size="lg" disabled={busy || gate.locked}>
            {w.save}
          </Button>
        </div>
        <div className="mt-4">{note}</div>
      </form>
    );
  }

  return (
    <div>
      <ul className="divide-y divide-border">
        {week.days.map((d) => (
          <li
            key={d.weekday}
            aria-label={w.weekday(d.weekday)}
            className="flex items-center gap-3 py-3"
          >
            <span className="w-28 font-medium first-letter:uppercase">
              {w.weekday(d.weekday)}
            </span>
            <span className="flex-1 text-muted-foreground">
              {d.seatings.length === 0
                ? w.closedDay
                : d.seatings
                    .map((s) => `${pick(s.name, lang)} ${times(s)}`)
                    .join(" · ")}
            </span>
            <Button
              variant="outline"
              onClick={() =>
                setEditing({
                  weekday: d.weekday,
                  seatings: d.seatings.map((s) => ({
                    name: { ...s.name },
                    starts: s.starts,
                    last_arrival: s.last_arrival,
                    ends: s.ends,
                  })),
                })
              }
            >
              {w.editDay}
            </Button>
          </li>
        ))}
      </ul>
      <div className="mt-4">{note}</div>
    </div>
  );
}
