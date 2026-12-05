import { useCallback, useEffect, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import {
  addClosure,
  ApiError,
  closures as fetchClosures,
  reopen,
  type Closure,
} from "./api";
import { Sheet } from "./Sheet";
import { formatDate, pick, today, type Language, type Words } from "./i18n";

const input =
  "h-11 w-full rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50";

/** The closures to come, reopening them, and closing more days. */
export function ClosuresSheet({
  restaurant,
  lang,
  w,
  onChanged,
  onClose,
}: {
  restaurant: string;
  lang: Language;
  w: Words;
  /** The day view shows the change. */
  onChanged: () => void;
  onClose: () => void;
}) {
  const [list, setList] = useState<Closure[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [first, setFirst] = useState(today());
  const [last, setLast] = useState(today());
  const [note, setNote] = useState("");

  const load = useCallback(
    () => fetchClosures(restaurant).then(setList, () => setError(w.error)),
    [restaurant, w],
  );
  useEffect(() => {
    load();
  }, [load]);

  const act = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      await load();
      onChanged();
      return true;
    } catch (e) {
      setError(
        e instanceof ApiError
          ? e.code === "affects_bookings"
            ? w.bookingsInTheWay
            : (w.refused[e.code] ?? e.message)
          : w.error,
      );
      return false;
    } finally {
      setBusy(false);
    }
  };

  const days = (c: Closure) =>
    w.closedDays(formatDate(c.first, lang), formatDate(c.last, lang));

  return (
    <Sheet title={w.closuresTitle} w={w} onClose={onClose}>
      {list && list.length === 0 && (
        <p className="text-muted-foreground">{w.noClosures}</p>
      )}
      <ul className="divide-y divide-border">
        {list?.map((c) => (
          <li
            key={c.id}
            aria-label={days(c)}
            className="flex items-center gap-3 py-3"
          >
            <div className="min-w-0 flex-1">
              <p className="font-medium first-letter:uppercase">{days(c)}</p>
              <p className="text-sm text-muted-foreground">
                {[
                  c.seatings.length === 0
                    ? w.closedAllDay
                    : w.onlySeatings(
                        c.seatings.map((s) => pick(s.name, lang)).join(", "),
                      ),
                  c.note,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
            </div>
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => act(() => reopen(restaurant, c.id))}
            >
              {w.reopen}
            </Button>
          </li>
        ))}
      </ul>
      <form
        className="mt-6 space-y-3 border-t border-border pt-4"
        onSubmit={async (e) => {
          e.preventDefault();
          const ok = await act(() =>
            addClosure(
              restaurant,
              first,
              last < first ? first : last,
              note.trim() || null,
            ),
          );
          if (ok) setNote("");
        }}
      >
        <h3 className="font-medium">{w.addClosure}</h3>
        <div className="flex gap-2">
          <label className="block flex-1">
            <span className="mb-1 block text-sm font-medium">{w.firstDay}</span>
            <input
              type="date"
              required
              className={input}
              value={first}
              min={today()}
              onChange={(e) => {
                setFirst(e.target.value);
                if (last < e.target.value) setLast(e.target.value);
              }}
            />
          </label>
          <label className="block flex-1">
            <span className="mb-1 block text-sm font-medium">{w.lastDay}</span>
            <input
              type="date"
              required
              className={input}
              value={last}
              min={first}
              onChange={(e) => setLast(e.target.value)}
            />
          </label>
        </div>
        <label className="block">
          <span className="mb-1 block text-sm font-medium">
            {w.closureNote}{" "}
            <span className="font-normal text-muted-foreground">
              ({w.optional})
            </span>
          </span>
          <input
            className={input}
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </label>
        <Button type="submit" size="lg" variant="destructive" disabled={busy}>
          {w.addClosure}
        </Button>
      </form>
      {error && (
        <p
          role="alert"
          className="mt-4 rounded-lg bg-destructive/10 p-3 text-sm text-destructive"
        >
          {error}
        </p>
      )}
    </Sheet>
  );
}
