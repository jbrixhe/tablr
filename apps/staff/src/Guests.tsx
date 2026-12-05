import { useEffect, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import { ChevronLeft } from "lucide-react";
import {
  ApiError,
  changeGuest,
  confirmIdentity,
  eraseGuest,
  guestRecord,
  searchGuests,
  type Guest,
  type GuestRecord,
} from "./api";
import { Sheet } from "./Sheet";
import { formatDate, type Language, type Words } from "./i18n";

const input =
  "h-11 w-full rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50";

/** "3 visits · 1 no-show", or "First visit". */
export function track(
  g: { visits: number; no_shows: number },
  w: Words,
): string {
  if (g.visits === 0 && g.no_shows === 0) return w.firstVisit;
  return [
    g.visits > 0 && w.visits(g.visits),
    g.no_shows > 0 && w.noShows(g.no_shows),
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Finding a Guest, then their record. */
export function GuestsSheet({
  restaurant,
  lang,
  w,
  manager = false,
  onClose,
}: {
  restaurant: string;
  lang: Language;
  w: Words;
  /** A Manager may delete a Guest at their request. */
  manager?: boolean;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Guest[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const [erased, setErased] = useState(false);

  useEffect(() => {
    let current = true;
    // Typing settles before the search goes out.
    const timer = setTimeout(
      () =>
        searchGuests(restaurant, query).then(
          (g) => {
            if (!current) return;
            setFound(g);
            setFailed(false);
          },
          () => current && setFailed(true),
        ),
      query ? 250 : 0,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [restaurant, query]);

  if (open)
    return (
      <Sheet title={w.guestRecord} w={w} onClose={onClose}>
        <Button
          variant="ghost"
          className="-ml-2 mb-2"
          onClick={() => setOpen(null)}
        >
          <ChevronLeft /> {w.back}
        </Button>
        <GuestRecordPanel
          restaurant={restaurant}
          id={open}
          lang={lang}
          w={w}
          onErased={
            manager
              ? () => {
                  setFound((f) => f?.filter((g) => g.id !== open) ?? null);
                  setErased(true);
                  setOpen(null);
                }
              : undefined
          }
        />
      </Sheet>
    );

  return (
    <Sheet title={w.guestsTitle} w={w} onClose={onClose}>
      <input
        type="search"
        aria-label={w.searchGuests}
        placeholder={w.searchGuests}
        className={input}
        value={query}
        autoFocus
        onChange={(e) => setQuery(e.target.value)}
      />
      {erased && (
        <p role="status" className="mt-4 text-sm text-emerald-700">
          {w.guestErased}
        </p>
      )}
      {failed && (
        <p role="alert" className="mt-4 text-destructive">
          {w.error}
        </p>
      )}
      {found && found.length === 0 && (
        <p className="mt-4 text-muted-foreground">{w.noGuests}</p>
      )}
      <ul className="mt-4 divide-y divide-border">
        {found?.map((g) => (
          <li key={g.id}>
            <button
              type="button"
              className="w-full py-3 text-left hover:bg-muted/50"
              onClick={() => {
                setErased(false);
                setOpen(g.id);
              }}
            >
              <span className="block font-medium">{g.name}</span>
              <span className="block text-sm text-muted-foreground">
                {[g.phone, g.email, track(g, w)].filter(Boolean).join(" · ")}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </Sheet>
  );
}

/** A Guest's details, Staff's note, and every Booking they made. */
export function GuestRecordPanel({
  restaurant,
  id,
  lang,
  w,
  onErased,
}: {
  restaurant: string;
  id: string;
  lang: Language;
  w: Words;
  /** Given to a Manager: they may delete the Guest at their request. */
  onErased?: () => void;
}) {
  const [record, setRecord] = useState<GuestRecord | null>(null);
  const [failed, setFailed] = useState(false);
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    let current = true;
    guestRecord(restaurant, id).then(
      (r) => current && setRecord(r),
      () => current && setFailed(true),
    );
    return () => {
      current = false;
    };
  }, [restaurant, id]);

  if (failed)
    return (
      <p role="alert" className="text-destructive">
        {w.error}
      </p>
    );
  if (!record) return <p className="text-muted-foreground">{w.loading}</p>;
  const g = record.guest;

  if (editing)
    return (
      <GuestForm
        record={record}
        restaurant={restaurant}
        w={w}
        onSaved={(r) => {
          setRecord(r);
          setEditing(false);
        }}
        onBack={() => setEditing(false)}
      />
    );

  return (
    <div>
      <p className="text-lg font-semibold">{g.name}</p>
      <p className="text-muted-foreground">
        {[g.phone, g.email].filter(Boolean).join(" · ")}
      </p>
      <p className="mt-2 text-sm">
        {[
          track(g, w),
          g.cancellations > 0 && w.cancellations(g.cancellations),
          g.last_visit && w.lastVisit(formatDate(g.last_visit, lang)),
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {g.note && (
        <p className="mt-3 rounded-lg bg-amber-50 p-3 text-sm whitespace-pre-line">
          {g.note}
        </p>
      )}
      <Button
        variant="outline"
        size="lg"
        className="mt-4"
        onClick={() => setEditing(true)}
      >
        {w.editGuest}
      </Button>
      {onErased && (
        <EraseGuest
          restaurant={restaurant}
          id={id}
          lang={lang}
          w={w}
          onErased={onErased}
        />
      )}
      <h3 className="mt-6 mb-2 font-medium">{w.history}</h3>
      <ul className="divide-y divide-border text-sm">
        {record.history.map((h) => (
          <li key={h.id} className="flex flex-wrap gap-x-3 py-2">
            <span className="font-medium first-letter:uppercase">
              {formatDate(h.date, lang)}
            </span>
            <span>{h.arrival}</span>
            <span className="text-muted-foreground">
              {w.people(h.party_size)}
            </span>
            <span className="text-muted-foreground">
              {h.outcome
                ? h.outcome === "arrived"
                  ? w.arrived
                  : w.noShow
                : w.status[h.status]}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function GuestForm({
  record,
  restaurant,
  w,
  onSaved,
  onBack,
}: {
  record: GuestRecord;
  restaurant: string;
  w: Words;
  onSaved: (r: GuestRecord) => void;
  onBack: () => void;
}) {
  const g = record.guest;
  const [name, setName] = useState(g.name);
  const [phone, setPhone] = useState(g.phone ?? "");
  const [email, setEmail] = useState(g.email ?? "");
  const [note, setNote] = useState(g.note ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const field = (label: string, el: React.ReactNode) => (
    <label className="block">
      <span className="mb-1 block text-sm font-medium">{label}</span>
      {el}
    </label>
  );
  return (
    <form
      className="space-y-4"
      onSubmit={async (e) => {
        e.preventDefault();
        setBusy(true);
        setError(null);
        try {
          onSaved(
            await changeGuest(restaurant, g.id, {
              name,
              phone: phone.trim() || null,
              email: email.trim() || null,
              note: note.trim() || null,
            }),
          );
        } catch (err) {
          setError(err instanceof ApiError ? err.message : w.error);
        } finally {
          setBusy(false);
        }
      }}
    >
      {field(
        w.name,
        <input
          className={input}
          value={name}
          required
          onChange={(e) => setName(e.target.value)}
        />,
      )}
      {field(
        w.phone,
        <input
          type="tel"
          className={input}
          value={phone}
          onChange={(e) => setPhone(e.target.value)}
        />,
      )}
      {field(
        w.email,
        <input
          type="email"
          className={input}
          value={email}
          onChange={(e) => setEmail(e.target.value)}
        />,
      )}
      {field(
        w.guestNote,
        <textarea
          className={`${input} h-24 py-2`}
          value={note}
          maxLength={1000}
          onChange={(e) => setNote(e.target.value)}
        />,
      )}
      <div className="flex gap-2">
        <Button type="submit" size="lg" disabled={busy}>
          {w.save}
        </Button>
        <Button type="button" size="lg" variant="outline" onClick={onBack}>
          {w.back}
        </Button>
      </div>
      {error && (
        <p
          role="alert"
          className="rounded-lg bg-destructive/10 p-3 text-sm text-destructive"
        >
          {error}
        </p>
      )}
    </form>
  );
}

/** Two steps: what deleting means, then for good. */
function EraseGuest({
  restaurant,
  id,
  lang,
  w,
  onErased,
}: {
  restaurant: string;
  id: string;
  lang: Language;
  w: Words;
  onErased: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<
    "upcoming" | "confirm" | "error" | null
  >(null);

  const erase = async () => {
    setBusy(true);
    setProblem(null);
    try {
      await eraseGuest(restaurant, id);
      onErased();
    } catch (e) {
      setProblem(
        e instanceof ApiError && e.code === "confirmation_required"
          ? "confirm"
          : e instanceof ApiError && e.code === "invalid"
            ? "upcoming"
            : "error",
      );
    } finally {
      setBusy(false);
    }
  };

  if (!asking)
    return (
      <Button
        variant="ghost"
        className="mt-2 ml-2 text-destructive"
        onClick={() => setAsking(true)}
      >
        {w.eraseGuest}
      </Button>
    );
  return (
    <div className="mt-4 rounded-lg border border-destructive/40 p-3 text-sm">
      <p>{w.eraseGuestExplained}</p>
      {problem && (
        <p role="alert" className="mt-2 text-destructive">
          {problem === "upcoming"
            ? w.eraseGuestUpcoming
            : problem === "confirm"
              ? w.eraseGuestConfirm
              : w.error}
        </p>
      )}
      <div className="mt-3 flex flex-wrap gap-2">
        {problem === "confirm" ? (
          <Button onClick={() => confirmIdentity(lang)}>
            {w.confirmIdentity}
          </Button>
        ) : (
          <Button variant="destructive" disabled={busy} onClick={erase}>
            {w.eraseGuestForGood}
          </Button>
        )}
        <Button variant="outline" onClick={() => setAsking(false)}>
          {w.keepGuest}
        </Button>
      </div>
    </div>
  );
}
