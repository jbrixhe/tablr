import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Button } from "@tablr/ui/components/button";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { BookingSheet, NewBookingSheet } from "./Actions";
import { day as fetchDay, type Day, type StaffBooking } from "./api";
import {
  addDays,
  formatDate,
  pick,
  today,
  words,
  type Language,
  type Words,
} from "./i18n";

/** How often the day is read again, so online Bookings show up on their own. */
const REFRESH_MS = 30_000;

const ACTIVE = new Set(["unverified", "pending", "confirmed"]);

function dateInAddress(): string {
  const d = new URLSearchParams(location.search).get("date");
  return d && /^\d{4}-\d{2}-\d{2}$/.test(d) ? d : today();
}

/** A day of service: each Seating with its Bookings. */
export function DayView({
  lang,
  restaurant,
  switcher,
  onLogOut,
}: {
  lang: Language;
  restaurant: string;
  switcher?: ReactNode;
  onLogOut?: () => void;
}) {
  const w = words[lang];
  const [date, setDate] = useState(dateInAddress);
  const [loaded, setLoaded] = useState<{ date: string; day: Day } | null>(null);
  const [failed, setFailed] = useState(false);
  const [reloads, setReloads] = useState(0);
  const [open, setOpen] = useState<
    | { kind: "booking"; id: string }
    | { kind: "new" }
    | { kind: "walk-in" }
    | null
  >(null);
  const close = useCallback(() => setOpen(null), []);
  const done = () => {
    setOpen(null);
    setReloads((n) => n + 1);
  };

  useEffect(() => {
    const url = new URL(location.href);
    url.searchParams.set("date", date);
    history.replaceState(null, "", url);
    let current = true;
    const load = () =>
      fetchDay(restaurant, date).then(
        (day) => {
          if (!current) return;
          setLoaded({ date, day });
          setFailed(false);
        },
        () => current && setFailed(true),
      );
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [restaurant, date, reloads]);

  const day = loaded?.date === date ? loaded.day : null;

  return (
    <div className="min-h-screen">
      <header className="sticky top-0 z-10 border-b border-border bg-background">
        <div className="mx-auto flex max-w-3xl flex-wrap items-center gap-2 px-4 py-3">
          <span className="mr-auto text-lg font-semibold">
            {day?.restaurant ?? loaded?.day.restaurant}
          </span>
          {switcher}
          {onLogOut && (
            <Button variant="ghost" onClick={onLogOut}>
              {w.logOut}
            </Button>
          )}
        </div>
        <nav className="mx-auto flex max-w-3xl items-center gap-2 px-4 pb-3">
          <Button
            variant="outline"
            size="icon-lg"
            aria-label={w.previousDay}
            onClick={() => setDate(addDays(date, -1))}
          >
            <ChevronLeft />
          </Button>
          <h1 className="min-w-0 flex-1 text-center text-base font-medium first-letter:uppercase">
            {formatDate(date, lang)}
          </h1>
          <Button
            variant="outline"
            size="icon-lg"
            aria-label={w.nextDay}
            onClick={() => setDate(addDays(date, 1))}
          >
            <ChevronRight />
          </Button>
          {date !== today() && (
            <Button
              variant="secondary"
              size="lg"
              onClick={() => setDate(today())}
            >
              {w.today}
            </Button>
          )}
        </nav>
        <div className="mx-auto flex max-w-3xl gap-2 px-4 pb-3">
          <Button
            size="lg"
            className="h-11 flex-1 text-base"
            onClick={() => setOpen({ kind: "new" })}
          >
            <Plus /> {w.newBooking}
          </Button>
          {date === today() && (
            <Button
              size="lg"
              variant="secondary"
              className="h-11 flex-1 text-base"
              onClick={() => setOpen({ kind: "walk-in" })}
            >
              {w.walkInButton}
            </Button>
          )}
        </div>
      </header>
      <main className="mx-auto max-w-3xl space-y-6 px-4 py-6">
        {failed && (
          <p
            role="alert"
            className="rounded-lg bg-destructive/10 p-3 text-destructive"
          >
            {w.error}
          </p>
        )}
        {!day ? (
          !failed && <p className="text-muted-foreground">{w.loading}</p>
        ) : (
          <Seatings
            day={day}
            lang={lang}
            onOpen={(b) => setOpen({ kind: "booking", id: b.id })}
          />
        )}
      </main>
      {open && open.kind !== "booking" && (
        <NewBookingSheet
          date={date}
          walkIn={open.kind === "walk-in"}
          restaurant={restaurant}
          w={w}
          onDone={done}
          onClose={close}
        />
      )}
      {open?.kind === "booking" && day && selected(day, open.id) && (
        <BookingSheet
          booking={selected(day, open.id)!}
          day={day}
          restaurant={restaurant}
          lang={lang}
          w={w}
          onDone={done}
          onClose={close}
        />
      )}
    </div>
  );
}

function selected(day: Day, id: string): StaffBooking | undefined {
  return day.bookings.find((b) => b.id === id);
}

function Seatings({
  day,
  lang,
  onOpen,
}: {
  day: Day;
  lang: Language;
  onOpen: (b: StaffBooking) => void;
}) {
  const w = words[lang];
  const tableNames = new Map(day.tables.map((t) => [t.id, t.name]));
  const starts = new Set(day.seatings.map((s) => s.starts));
  const outside = day.bookings.filter((b) => !starts.has(b.seating_starts));

  if (day.seatings.length === 0 && day.bookings.length === 0)
    return <p className="text-muted-foreground">{w.closed}</p>;
  return (
    <>
      {day.seatings.map((s) => (
        <SeatingSection
          key={s.starts}
          title={`${pick(s.name, lang)} · ${s.starts}–${s.ends}`}
          bookings={day.bookings.filter((b) => b.seating_starts === s.starts)}
          tableNames={tableNames}
          w={w}
          onOpen={onOpen}
        />
      ))}
      {outside.length > 0 && (
        <SeatingSection
          title={w.otherTimes}
          bookings={outside}
          tableNames={tableNames}
          w={w}
          onOpen={onOpen}
        />
      )}
    </>
  );
}

function SeatingSection({
  title,
  bookings,
  tableNames,
  w,
  onOpen,
}: {
  title: string;
  bookings: StaffBooking[];
  tableNames: Map<string, string>;
  w: Words;
  onOpen: (b: StaffBooking) => void;
}) {
  const active = bookings.filter((b) => ACTIVE.has(b.status));
  const ended = bookings.filter((b) => !ACTIVE.has(b.status));
  const covers = active.reduce((n, b) => n + b.party_size, 0);
  return (
    <section aria-label={title}>
      <div className="mb-2 flex items-baseline justify-between gap-2">
        <h2 className="text-lg font-semibold">{title}</h2>
        <span className="text-sm text-muted-foreground">
          {w.covers(covers)} · {w.bookings(active.length)}
        </span>
      </div>
      {active.length === 0 ? (
        <p className="rounded-xl bg-background p-4 text-muted-foreground">
          {w.noBookings}
        </p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-xl bg-background shadow-sm">
          {active.map((b) => (
            <BookingRow
              key={b.id}
              b={b}
              tableNames={tableNames}
              w={w}
              onOpen={onOpen}
            />
          ))}
        </ul>
      )}
      {ended.length > 0 && (
        <details className="mt-2">
          <summary className="cursor-pointer py-2 text-sm text-muted-foreground">
            {w.ended(ended.length)}
          </summary>
          <ul className="divide-y divide-border overflow-hidden rounded-xl bg-background opacity-70">
            {ended.map((b) => (
              <BookingRow
                key={b.id}
                b={b}
                tableNames={tableNames}
                w={w}
                onOpen={onOpen}
              />
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}

const BADGE: Record<string, string> = {
  pending: "bg-amber-100 text-amber-900",
  unverified: "bg-sky-100 text-sky-900",
  confirmed: "bg-emerald-100 text-emerald-900",
};

function BookingRow({
  b,
  tableNames,
  w,
  onOpen,
}: {
  b: StaffBooking;
  tableNames: Map<string, string>;
  w: Words;
  onOpen: (b: StaffBooking) => void;
}) {
  const tables = b.tables.map((t) => tableNames.get(t) ?? "?").join(" + ");
  return (
    <li aria-label={`${b.arrival} ${b.name ?? w.walkIn}`}>
      <button
        type="button"
        className="flex w-full gap-4 p-4 text-left hover:bg-muted/50"
        onClick={() => onOpen(b)}
      >
        <div className="w-14 shrink-0 text-lg font-semibold tabular-nums">
          {b.arrival}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-3">
            <span className="font-medium">{b.name ?? w.walkIn}</span>
            <span className="text-muted-foreground">
              {w.people(b.party_size)}
            </span>
            <span className="text-muted-foreground">{tables || w.noTable}</span>
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-sm">
            <span
              className={`rounded px-1.5 py-0.5 ${BADGE[b.status] ?? "bg-muted"}`}
            >
              {w.status[b.status]}
            </span>
            {b.outcome && (
              <span className="rounded bg-muted px-1.5 py-0.5">
                {b.outcome === "arrived" ? w.arrived : w.noShow}
              </span>
            )}
            <span className="text-muted-foreground">
              {w.channel[b.channel]}
            </span>
            {b.phone && (
              <span className="text-muted-foreground">{b.phone}</span>
            )}
          </div>
          {b.note && (
            <p className="mt-1 text-sm whitespace-pre-line">{b.note}</p>
          )}
        </div>
      </button>
    </li>
  );
}
