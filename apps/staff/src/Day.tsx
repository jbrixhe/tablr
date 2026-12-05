import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Button } from "@tablr/ui/components/button";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { BookingSheet, NewBookingSheet, SeatingSheet } from "./Actions";
import { ClosuresSheet } from "./Closures";
import { GuestsSheet } from "./Guests";
import { ApiError, day as fetchDay, type Day, type StaffBooking } from "./api";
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

/** Keeps a tablet's screen on while the day is shown, where the browser can. */
function useWakeLock() {
  useEffect(() => {
    let lock: WakeLockSentinel | null = null;
    const take = () => {
      if (document.visibilityState !== "visible") return;
      navigator.wakeLock?.request("screen").then(
        (l) => (lock = l),
        () => {},
      );
    };
    take();
    document.addEventListener("visibilitychange", take);
    return () => {
      document.removeEventListener("visibilitychange", take);
      lock?.release().catch(() => {});
    };
  }, []);
}

type Open =
  | { kind: "booking"; id: string }
  | { kind: "new" }
  | { kind: "walk-in" }
  | { kind: "seating"; starts: string; title: string; count: number }
  | { kind: "guests" }
  | { kind: "closures" };

/** What the Seatings need to show their Bookings. */
type View = {
  w: Words;
  tableNames: Map<string, string>;
  /** Bookings that appeared while the day was shown, until opened. */
  fresh: Set<string>;
  onOpen: (b: StaffBooking) => void;
  onCancelSeating: (starts: string, title: string, count: number) => void;
};

/** A day of service: each Seating with its Bookings. */
export function DayView({
  lang,
  restaurant,
  switcher,
  onSettings,
  onLogOut,
}: {
  lang: Language;
  restaurant: string;
  switcher?: ReactNode;
  /** A Manager opens the settings. */
  onSettings?: () => void;
  onLogOut?: () => void;
}) {
  const w = words[lang];
  const [date, setDate] = useState(dateInAddress);
  const [loaded, setLoaded] = useState<{ date: string; day: Day } | null>(null);
  const [failed, setFailed] = useState(false);
  const [reloads, setReloads] = useState(0);
  const [open, setOpen] = useState<Open | null>(null);
  const [fresh, setFresh] = useState<Set<string>>(new Set());
  // The Bookings already seen on this day, and whether the next read follows
  // a change made here (whose Bookings are not news).
  const seen = useRef<{ key: string; ids: Set<string> } | null>(null);
  const ownChange = useRef(false);
  useWakeLock();

  const close = useCallback(() => setOpen(null), []);
  const reload = () => {
    ownChange.current = true;
    setReloads((n) => n + 1);
  };
  const done = () => {
    setOpen(null);
    reload();
  };

  useEffect(() => {
    const url = new URL(location.href);
    url.searchParams.set("date", date);
    history.replaceState(null, "", url);
    let current = true;
    const key = `${restaurant} ${date}`;
    const load = () =>
      fetchDay(restaurant, date).then(
        (day) => {
          if (!current) return;
          const ids = day.bookings.map((b) => b.id);
          if (seen.current?.key !== key || ownChange.current) {
            if (seen.current?.key !== key) setFresh(new Set());
            seen.current = {
              key,
              ids: new Set([
                ...(seen.current?.key === key ? seen.current.ids : []),
                ...ids,
              ]),
            };
            ownChange.current = false;
          } else {
            const known = seen.current.ids;
            const arrived = ids.filter((id) => !known.has(id));
            if (arrived.length > 0) {
              arrived.forEach((id) => known.add(id));
              setFresh((f) => new Set([...f, ...arrived]));
            }
          }
          setLoaded({ date, day });
          setFailed(false);
        },
        (e) => {
          if (!current) return;
          // Logged out, or the tablet was unpaired: back to the start.
          if (e instanceof ApiError && e.status === 401) location.reload();
          else setFailed(true);
        },
      );
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [restaurant, date, reloads]);

  const day = loaded?.date === date ? loaded.day : null;
  const toAccept =
    day?.bookings.filter((b) => b.status === "pending").length ?? 0;
  const view: View = {
    w,
    tableNames: new Map(day?.tables.map((t) => [t.id, t.name])),
    fresh,
    onOpen: (b) => {
      setFresh((f) => {
        const rest = new Set(f);
        rest.delete(b.id);
        return rest;
      });
      setOpen({ kind: "booking", id: b.id });
    },
    onCancelSeating: (starts, title, count) =>
      setOpen({ kind: "seating", starts, title, count }),
  };

  return (
    <div className="min-h-screen">
      <header className="sticky top-0 z-10 border-b border-border bg-background">
        <div className="mx-auto flex max-w-3xl flex-wrap items-center gap-2 px-4 py-3">
          <span className="mr-auto text-lg font-semibold">
            {day?.restaurant ?? loaded?.day.restaurant}
          </span>
          {toAccept > 0 && (
            <span className="rounded-full bg-amber-100 px-3 py-1 text-sm font-medium text-amber-900">
              {w.toAccept(toAccept)}
            </span>
          )}
          <Button variant="outline" onClick={() => setOpen({ kind: "guests" })}>
            {w.guests}
          </Button>
          <Button
            variant="outline"
            onClick={() => setOpen({ kind: "closures" })}
          >
            {w.closures}
          </Button>
          {onSettings && (
            <Button variant="outline" onClick={onSettings}>
              {w.settings}
            </Button>
          )}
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
          <Seatings day={day} lang={lang} view={view} />
        )}
      </main>
      {(open?.kind === "new" || open?.kind === "walk-in") && (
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
      {open?.kind === "guests" && (
        <GuestsSheet
          restaurant={restaurant}
          lang={lang}
          w={w}
          manager={onSettings !== undefined}
          onClose={close}
        />
      )}
      {open?.kind === "closures" && (
        <ClosuresSheet
          restaurant={restaurant}
          lang={lang}
          w={w}
          onChanged={reload}
          onClose={close}
        />
      )}
      {open?.kind === "seating" && (
        <SeatingSheet
          date={date}
          starts={open.starts}
          title={open.title}
          count={open.count}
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
  view,
}: {
  day: Day;
  lang: Language;
  view: View;
}) {
  const starts = new Set(day.seatings.map((s) => s.starts));
  const outside = day.bookings.filter((b) => !starts.has(b.seating_starts));

  if (day.seatings.length === 0 && day.bookings.length === 0)
    return <p className="text-muted-foreground">{view.w.closed}</p>;
  return (
    <>
      {day.seatings.map((s) => {
        const bookings = day.bookings.filter(
          (b) => b.seating_starts === s.starts,
        );
        const held = new Set(
          bookings
            .filter((b) => ACTIVE.has(b.status) && b.outcome !== "no_show")
            .flatMap((b) => b.tables),
        );
        return (
          <SeatingSection
            key={s.starts}
            starts={s.starts}
            title={`${pick(s.name, lang)} · ${s.starts}–${s.ends}`}
            bookings={bookings}
            free={day.tables.filter((t) => !held.has(t.id)).length}
            view={view}
          />
        );
      })}
      {outside.length > 0 && (
        <SeatingSection
          title={view.w.otherTimes}
          bookings={outside}
          view={view}
        />
      )}
    </>
  );
}

function SeatingSection({
  starts,
  title,
  bookings,
  free,
  view,
}: {
  /** None for the Bookings outside today's Seatings. */
  starts?: string;
  title: string;
  bookings: StaffBooking[];
  free?: number;
  view: View;
}) {
  const w = view.w;
  const active = bookings.filter((b) => ACTIVE.has(b.status));
  const ended = bookings.filter((b) => !ACTIVE.has(b.status));
  const covers = active.reduce((n, b) => n + b.party_size, 0);
  return (
    <section aria-label={title}>
      <div className="mb-2 flex flex-wrap items-baseline justify-between gap-x-2">
        <h2 className="text-lg font-semibold">{title}</h2>
        <span className="text-sm text-muted-foreground">
          {w.covers(covers)} · {w.bookings(active.length)}
          {free !== undefined && ` · ${w.freeTables(free)}`}
        </span>
      </div>
      {active.length === 0 ? (
        <p className="rounded-xl bg-background p-4 text-muted-foreground">
          {w.noBookings}
        </p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-xl bg-background shadow-sm">
          {active.map((b) => (
            <BookingRow key={b.id} b={b} view={view} />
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
              <BookingRow key={b.id} b={b} view={view} />
            ))}
          </ul>
        </details>
      )}
      {starts && (
        <div className="mt-1 text-right">
          <Button
            variant="ghost"
            className="text-muted-foreground"
            onClick={() => view.onCancelSeating(starts, title, active.length)}
          >
            {active.length > 0 ? w.cancelSeating : w.closeSeating}
          </Button>
        </div>
      )}
    </section>
  );
}

const BADGE: Record<string, string> = {
  pending: "bg-amber-100 text-amber-900",
  unverified: "bg-sky-100 text-sky-900",
  confirmed: "bg-emerald-100 text-emerald-900",
};

function BookingRow({ b, view }: { b: StaffBooking; view: View }) {
  const w = view.w;
  const tables = b.tables.map((t) => view.tableNames.get(t) ?? "?").join(" + ");
  return (
    <li aria-label={`${b.arrival} ${b.name ?? w.walkIn}`}>
      <button
        type="button"
        className="flex w-full gap-4 p-4 text-left hover:bg-muted/50"
        onClick={() => view.onOpen(b)}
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
            {view.fresh.has(b.id) && (
              <span className="rounded bg-primary px-1.5 py-0.5 text-xs font-medium text-primary-foreground">
                {w.newMark}
              </span>
            )}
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
          {b.guest?.note && (
            <p className="mt-1 text-sm whitespace-pre-line text-amber-900">
              {b.guest.note}
            </p>
          )}
          {b.guest && b.guest.no_shows > 0 && (
            <p className="mt-1 text-sm font-medium text-destructive">
              {w.noShows(b.guest.no_shows)}
            </p>
          )}
        </div>
      </button>
    </li>
  );
}
