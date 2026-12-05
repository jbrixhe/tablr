import { useState, type ReactNode } from "react";
import { Button } from "@tablr/ui/components/button";
import { ChevronLeft } from "lucide-react";
import {
  ApiError,
  cancelBooking,
  cancelSeating,
  changeBooking,
  closeSeating,
  confirmBooking,
  createBooking,
  declineBooking,
  moveTables,
  setOutcome,
  type Day,
  type StaffBooking,
} from "./api";
import { GuestRecordPanel, track } from "./Guests";
import { Sheet } from "./Sheet";
import {
  formatDate,
  nowTime,
  pick,
  today,
  type Language,
  type Words,
} from "./i18n";

const ACTIVE = new Set(["unverified", "pending", "confirmed"]);

/** What went wrong, in words Staff understand. */
function refusal(e: unknown, w: Words): string {
  if (e instanceof ApiError) return w.refused[e.code] ?? e.message;
  return w.error;
}

/** Runs one action at a time, and says why one was refused. */
function useAction(w: Words, onDone: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      onDone();
    } catch (e) {
      setError(refusal(e, w));
    } finally {
      setBusy(false);
    }
  };
  const alert = error && (
    <p
      role="alert"
      className="mt-4 rounded-lg bg-destructive/10 p-3 text-sm text-destructive"
    >
      {error}
    </p>
  );
  return { busy, run, alert };
}

/** What Staff can do with one Booking. */
export function BookingSheet({
  booking: b,
  day,
  restaurant,
  lang,
  w,
  onDone,
  onClose,
}: {
  booking: StaffBooking;
  day: Day;
  restaurant: string;
  lang: Language;
  w: Words;
  /** After a change: read the day again and close. */
  onDone: () => void;
  onClose: () => void;
}) {
  const [mode, setMode] = useState<
    "actions" | "tables" | "accept" | "change" | "cancel" | "guest"
  >("actions");
  const { busy, run, alert } = useAction(w, onDone);
  const active = ACTIVE.has(b.status);
  // Arrived and No-show once the Seating has started, on its own day.
  const started =
    b.date < today() || (b.date === today() && nowTime() >= b.seating_starts);
  const title = `${b.arrival} · ${b.name ?? w.walkIn} · ${w.people(b.party_size)}`;

  if (mode === "tables" || mode === "accept")
    return (
      <Sheet title={title} w={w} onClose={onClose}>
        <TablePicker
          booking={b}
          day={day}
          lang={lang}
          w={w}
          busy={busy}
          submit={mode === "accept" ? w.acceptHere : w.moveHere}
          onBack={() => setMode("actions")}
          onChoose={(tables) =>
            run(() =>
              mode === "accept"
                ? confirmBooking(restaurant, b.id, tables)
                : moveTables(restaurant, b.id, tables),
            )
          }
        />
        {alert}
      </Sheet>
    );

  if (mode === "guest" && b.guest)
    return (
      <Sheet title={title} w={w} onClose={onClose}>
        <Button
          variant="ghost"
          className="-ml-2 mb-2"
          onClick={() => setMode("actions")}
        >
          <ChevronLeft /> {w.back}
        </Button>
        <GuestRecordPanel
          restaurant={restaurant}
          id={b.guest.id}
          lang={lang}
          w={w}
        />
      </Sheet>
    );

  if (mode === "change")
    return (
      <Sheet title={title} w={w} onClose={onClose}>
        <ChangeForm
          booking={b}
          w={w}
          busy={busy}
          onBack={() => setMode("actions")}
          onSave={(change) =>
            run(() => changeBooking(restaurant, b.id, change))
          }
        />
        {alert}
      </Sheet>
    );

  if (mode === "cancel")
    return (
      <Sheet title={title} w={w} onClose={onClose}>
        <p className="font-medium">{w.cancelConfirm}</p>
        {b.email && (
          <p className="mt-1 text-muted-foreground">{w.guestIsTold}</p>
        )}
        <div className="mt-6 flex gap-2">
          <Button
            variant="destructive"
            size="lg"
            disabled={busy}
            onClick={() => run(() => cancelBooking(restaurant, b.id))}
          >
            {w.cancelBooking}
          </Button>
          <Button
            variant="outline"
            size="lg"
            onClick={() => setMode("actions")}
          >
            {w.keep}
          </Button>
        </div>
        {alert}
      </Sheet>
    );

  const big = "h-12 justify-center text-base";
  return (
    <Sheet title={title} w={w} onClose={onClose}>
      {b.phone && (
        <p>
          <a className="underline" href={`tel:${b.phone}`}>
            {b.phone}
          </a>
        </p>
      )}
      {b.email && <p className="text-muted-foreground">{b.email}</p>}
      {b.note && <p className="mt-2 whitespace-pre-line">{b.note}</p>}
      <p className="mt-2 text-sm text-muted-foreground">
        {w.status[b.status]} · {w.channel[b.channel]}
      </p>
      {b.guest && (
        <div className="mt-3 rounded-lg bg-muted/60 p-3 text-sm">
          <p
            className={
              b.guest.no_shows > 0 ? "font-medium text-destructive" : ""
            }
          >
            {track(b.guest, w)}
            {b.guest.name !== b.name && ` · ${w.knownAs(b.guest.name)}`}
          </p>
          {b.guest.note && (
            <p className="mt-1 whitespace-pre-line">{b.guest.note}</p>
          )}
          <Button
            variant="link"
            className="h-auto px-0"
            onClick={() => setMode("guest")}
          >
            {w.guestRecord}
          </Button>
        </div>
      )}
      <div className="mt-6 grid grid-cols-2 gap-2">
        {b.status === "pending" && (
          <>
            <Button
              className={big}
              disabled={busy}
              onClick={() =>
                b.tables.length === 0
                  ? setMode("accept")
                  : run(() => confirmBooking(restaurant, b.id))
              }
            >
              {w.accept}
            </Button>
            <Button
              className={big}
              variant="destructive"
              disabled={busy}
              onClick={() => run(() => declineBooking(restaurant, b.id))}
            >
              {w.decline}
            </Button>
          </>
        )}
        {b.status === "confirmed" && started && !b.outcome && (
          <>
            <Button
              className={big}
              disabled={busy}
              onClick={() => run(() => setOutcome(restaurant, b.id, "arrived"))}
            >
              {w.markArrived}
            </Button>
            <Button
              className={big}
              variant="secondary"
              disabled={busy}
              onClick={() => run(() => setOutcome(restaurant, b.id, "no_show"))}
            >
              {w.markNoShow}
            </Button>
          </>
        )}
        {b.outcome && (
          <Button
            className={`${big} col-span-2`}
            variant="outline"
            disabled={busy}
            onClick={() => run(() => setOutcome(restaurant, b.id, null))}
          >
            {w.clearOutcome}
          </Button>
        )}
        {active && b.outcome !== "no_show" && b.status !== "pending" && (
          <Button
            className={big}
            variant="outline"
            onClick={() => setMode("tables")}
          >
            {w.moveTables}
          </Button>
        )}
        {active && !b.outcome && (
          <Button
            className={big}
            variant="outline"
            onClick={() => setMode("change")}
          >
            {w.change}
          </Button>
        )}
        {active && !b.outcome && (
          <Button
            className={`${big} col-span-2`}
            variant="ghost"
            onClick={() => setMode("cancel")}
          >
            {w.cancelBooking}
          </Button>
        )}
      </div>
      {alert}
    </Sheet>
  );
}

/** The Seating's Tables, free ones to choose; the Booking's own are free to it. */
function TablePicker({
  booking: b,
  day,
  lang,
  w,
  busy,
  submit,
  onBack,
  onChoose,
}: {
  booking: StaffBooking;
  day: Day;
  lang: Language;
  w: Words;
  busy: boolean;
  submit: string;
  onBack: () => void;
  onChoose: (tables: string[]) => void;
}) {
  const [chosen, setChosen] = useState<string[]>(b.tables);
  const taken = new Set(
    day.bookings
      .filter(
        (o) =>
          o.id !== b.id &&
          o.seating_starts === b.seating_starts &&
          ACTIVE.has(o.status) &&
          o.outcome !== "no_show",
      )
      .flatMap((o) => o.tables),
  );
  const seats = day.tables
    .filter((t) => chosen.includes(t.id))
    .reduce((n, t) => n + t.max, 0);
  const toggle = (id: string) =>
    setChosen((c) => (c.includes(id) ? c.filter((t) => t !== id) : [...c, id]));
  const unchanged =
    chosen.length === b.tables.length &&
    chosen.every((t) => b.tables.includes(t));

  return (
    <div>
      <h3 className="mb-3 font-medium">{w.chooseTables}</h3>
      {day.areas.map((area) => {
        const tables = day.tables.filter((t) => t.area === area.id);
        if (tables.length === 0) return null;
        return (
          <div key={area.id} className="mb-4">
            <p className="mb-2 text-sm text-muted-foreground">
              {pick(area.name, lang)}
            </p>
            <div className="grid grid-cols-3 gap-2 sm:grid-cols-4">
              {tables.map((t) => {
                const isTaken = taken.has(t.id);
                const isChosen = chosen.includes(t.id);
                return (
                  <button
                    key={t.id}
                    type="button"
                    aria-pressed={isChosen}
                    disabled={isTaken}
                    onClick={() => toggle(t.id)}
                    className={`rounded-lg border p-2 text-left ${
                      isChosen
                        ? "border-primary bg-primary text-primary-foreground"
                        : "border-border bg-background"
                    } disabled:opacity-40`}
                  >
                    <span className="block font-medium">{t.name}</span>
                    <span className="block text-xs">
                      {isTaken ? w.taken : w.seats(t.min, t.max)}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        );
      })}
      {chosen.length > 0 && seats < b.party_size && (
        <p className="mb-2 text-sm text-destructive">
          {w.tooSmall(b.party_size)}
        </p>
      )}
      <div className="flex gap-2">
        <Button
          size="lg"
          disabled={
            busy || chosen.length === 0 || seats < b.party_size || unchanged
          }
          onClick={() => onChoose(chosen)}
        >
          {submit}
        </Button>
        <Button size="lg" variant="outline" onClick={onBack}>
          {w.back}
        </Button>
      </div>
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-sm font-medium">{label}</span>
      {children}
    </label>
  );
}

const input =
  "h-11 w-full rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50";

function ChangeForm({
  booking: b,
  w,
  busy,
  onBack,
  onSave,
}: {
  booking: StaffBooking;
  w: Words;
  busy: boolean;
  onBack: () => void;
  onSave: (change: {
    date?: string;
    arrival?: string;
    party_size?: number;
  }) => void;
}) {
  const [date, setDate] = useState(b.date);
  const [arrival, setArrival] = useState(b.arrival);
  const [party, setParty] = useState(b.party_size);
  const change = {
    ...(date !== b.date && { date }),
    ...(arrival !== b.arrival && { arrival }),
    ...(party !== b.party_size && { party_size: party }),
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        onSave(change);
      }}
      className="space-y-4"
    >
      <div className="grid grid-cols-3 gap-2">
        <Field label={w.date}>
          <input
            type="date"
            className={input}
            value={date}
            required
            onChange={(e) => setDate(e.target.value)}
          />
        </Field>
        <Field label={w.arrival}>
          <input
            type="time"
            className={input}
            value={arrival}
            required
            onChange={(e) => setArrival(e.target.value)}
          />
        </Field>
        <Field label={w.partySize}>
          <input
            type="number"
            min={1}
            className={input}
            value={party}
            required
            onChange={(e) => setParty(Number(e.target.value))}
          />
        </Field>
      </div>
      <div className="flex gap-2">
        <Button
          type="submit"
          size="lg"
          disabled={busy || Object.keys(change).length === 0}
        >
          {w.save}
        </Button>
        <Button type="button" size="lg" variant="outline" onClick={onBack}>
          {w.back}
        </Button>
      </div>
    </form>
  );
}

/** A Booking taken by phone, or a walk-in seated now. */
export function NewBookingSheet({
  date,
  walkIn,
  restaurant,
  w,
  onDone,
  onClose,
}: {
  date: string;
  walkIn: boolean;
  restaurant: string;
  w: Words;
  onDone: () => void;
  onClose: () => void;
}) {
  const [arrival, setArrival] = useState(walkIn ? nowTime() : "");
  const [party, setParty] = useState(2);
  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [email, setEmail] = useState("");
  const [note, setNote] = useState("");
  const { busy, run, alert } = useAction(w, onDone);
  const text = (s: string) => s.trim() || undefined;
  const optional = (label: string) =>
    walkIn ? `${label} (${w.optional})` : label;

  return (
    <Sheet
      title={walkIn ? w.walkInTitle : w.newBookingTitle}
      w={w}
      onClose={onClose}
    >
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          run(() =>
            createBooking(restaurant, {
              date,
              arrival,
              party_size: party,
              name: text(name),
              phone: text(phone),
              email: text(email),
              note: text(note),
            }),
          );
        }}
      >
        <div className="grid grid-cols-2 gap-2">
          <Field label={w.arrival}>
            <input
              type="time"
              className={input}
              value={arrival}
              required
              onChange={(e) => setArrival(e.target.value)}
            />
          </Field>
          <Field label={w.partySize}>
            <input
              type="number"
              min={1}
              className={input}
              value={party}
              required
              onChange={(e) => setParty(Number(e.target.value))}
            />
          </Field>
        </div>
        <Field label={optional(w.name)}>
          <input
            className={input}
            value={name}
            required={!walkIn}
            autoComplete="off"
            onChange={(e) => setName(e.target.value)}
          />
        </Field>
        <Field label={`${w.phone} (${w.optional})`}>
          <input
            type="tel"
            className={input}
            value={phone}
            autoComplete="off"
            onChange={(e) => setPhone(e.target.value)}
          />
        </Field>
        {!walkIn && (
          <Field label={`${w.email} (${w.optional})`}>
            <input
              type="email"
              className={input}
              value={email}
              autoComplete="off"
              onChange={(e) => setEmail(e.target.value)}
            />
          </Field>
        )}
        <Field label={`${w.note} (${w.optional})`}>
          <textarea
            className={`${input} h-20 py-2`}
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </Field>
        <Button
          type="submit"
          size="lg"
          className="h-12 w-full text-base"
          disabled={busy}
        >
          {walkIn ? w.seat : w.book}
        </Button>
      </form>
      {alert}
    </Sheet>
  );
}

/** Cancels every active Booking of one Seating, after asking. */
export function SeatingSheet({
  date,
  starts,
  title,
  count,
  restaurant,
  lang,
  w,
  onDone,
  onClose,
}: {
  date: string;
  starts: string;
  title: string;
  /** Its Bookings still to come; closing waits until they are cancelled. */
  count: number;
  restaurant: string;
  lang: Language;
  w: Words;
  onDone: () => void;
  onClose: () => void;
}) {
  const [cancelled, setCancelled] = useState(count === 0);
  const [note, setNote] = useState("");
  const { busy, run, alert } = useAction(w, onDone);
  const cancel = useAction(w, () => setCancelled(true));
  if (!cancelled)
    return (
      <Sheet title={w.cancelSeating} w={w} onClose={onClose}>
        <p className="font-medium">{w.cancelSeatingConfirm(title, count)}</p>
        <p className="mt-1 text-muted-foreground">{w.cancelSeatingGuests}</p>
        <div className="mt-6 flex gap-2">
          <Button
            variant="destructive"
            size="lg"
            disabled={cancel.busy}
            onClick={() =>
              cancel.run(() => cancelSeating(restaurant, date, starts))
            }
          >
            {w.cancelSeating}
          </Button>
          <Button variant="outline" size="lg" onClick={onClose}>
            {w.keep}
          </Button>
        </div>
        {cancel.alert}
      </Sheet>
    );
  return (
    <Sheet title={w.closeSeating} w={w} onClose={count > 0 ? onDone : onClose}>
      {count > 0 && <p className="mb-2 font-medium">{w.closeToo}</p>}
      <p className="font-medium">
        {w.closeSeatingConfirm(title, formatDate(date, lang))}
      </p>
      <p className="mt-1 text-muted-foreground">{w.closeSeatingHint}</p>
      <label className="mt-4 block">
        <span className="mb-1 block text-sm font-medium">
          {w.closureNote}{" "}
          <span className="font-normal text-muted-foreground">
            ({w.optional})
          </span>
        </span>
        <input
          className="h-11 w-full rounded-md border border-input bg-background px-3 text-base"
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      </label>
      <div className="mt-6 flex gap-2">
        <Button
          variant="destructive"
          size="lg"
          disabled={busy}
          onClick={() =>
            run(() =>
              closeSeating(restaurant, date, starts, note.trim() || null),
            )
          }
        >
          {w.closeSeating}
        </Button>
        <Button
          variant="outline"
          size="lg"
          onClick={count > 0 ? onDone : onClose}
        >
          {w.keep}
        </Button>
      </div>
      {alert}
    </Sheet>
  );
}
