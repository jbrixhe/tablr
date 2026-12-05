import { useEffect, useMemo, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import { restaurantTheme, type RestaurantTheme } from "@tablr/ui/lib/theme";
import {
  Api,
  ApiError,
  type GuestBooking,
  type RestaurantInfo,
  type SeatingChoice,
} from "./api";
import { formatDate, today } from "./dates";
import {
  MESSAGES,
  chooseLanguage,
  errorMessage,
  pick,
  type Language,
} from "./i18n";
import {
  AreaPicker,
  Calendar,
  PartySizePicker,
  Section,
  TimePicker,
  lastBookable,
} from "./Pickers";
import { Turnstile } from "./Turnstile";

export type WidgetProps = {
  /** Tablr's address, e.g. https://book.example.be */
  server: string;
  restaurant: string;
  /** Pre-filled by a Booking Link. */
  lang?: string | null;
  date?: string | null;
  party?: number | null;
  area?: string | null;
  /** A Manage Link's token: shows that Booking instead of the form. */
  manage?: string | null;
  theme?: Partial<RestaurantTheme>;
};

/** The Booking Widget: books a table, or manages one from a Manage Link. */
export function BookingWidget(props: WidgetProps) {
  const api = useMemo(
    () => new Api(props.server, props.restaurant),
    [props.server, props.restaurant],
  );
  const [info, setInfo] = useState<RestaurantInfo | null>(null);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    let gone = false;
    api
      .restaurant()
      .then((i) => !gone && setInfo(i))
      .catch(
        (e: unknown) =>
          !gone && setFailed(e instanceof ApiError ? e.code : "internal"),
      );
    return () => {
      gone = true;
    };
  }, [api]);

  const style = props.theme?.brand
    ? restaurantTheme({
        brandForeground: "#fff",
        ...props.theme,
        brand: props.theme.brand,
      })
    : undefined;
  const lang = chooseLanguage(
    info?.languages ?? ["fr"],
    props.lang,
    navigator.languages ?? [],
  );
  const t = MESSAGES[lang];

  return (
    <div
      style={style}
      className="bg-background p-4 text-foreground"
      lang={lang}
    >
      {failed && <p role="alert">{errorMessage(t, failed)}</p>}
      {!info && !failed && (
        <p className="text-sm text-muted-foreground">{t.loading}</p>
      )}
      {info &&
        (props.manage ? (
          <ManageBooking
            api={api}
            info={info}
            lang={lang}
            token={props.manage}
          />
        ) : (
          <NewBooking api={api} info={info} lang={lang} props={props} />
        ))}
    </div>
  );
}

/** The arrival times for a date, Party Size and Area; reloads when they change. */
function useSeatings(
  api: Api,
  date: string | null,
  party: number,
  area: string | null,
) {
  const [state, setState] = useState<{
    key: string;
    seatings?: SeatingChoice[];
    error?: string;
  }>();
  const key = `${date}|${party}|${area}`;
  useEffect(() => {
    if (!date) return;
    let gone = false;
    api
      .availability(date, party, area)
      .then((seatings) => !gone && setState({ key, seatings }))
      .catch(
        (e: unknown) =>
          !gone &&
          setState({ key, error: e instanceof ApiError ? e.code : "internal" }),
      );
    return () => {
      gone = true;
    };
  }, [api, date, party, area, key]);
  return state?.key === key ? state : undefined;
}

function Times({
  api,
  info,
  lang,
  date,
  party,
  area,
  time,
  onTime,
}: {
  api: Api;
  info: RestaurantInfo;
  lang: Language;
  date: string | null;
  party: number;
  area: string | null;
  time: string | null;
  onTime: (time: string, offer: SeatingChoice["offer"]) => void;
}) {
  const t = MESSAGES[lang];
  const seatings = useSeatings(api, date, party, area);
  return (
    <Section title={t.time}>
      {!date && <p className="text-sm text-muted-foreground">{t.pickDate}</p>}
      {date && !seatings && (
        <p className="text-sm text-muted-foreground">{t.loading}</p>
      )}
      {seatings?.error && <p role="alert">{errorMessage(t, seatings.error)}</p>}
      {seatings?.seatings && (
        <TimePicker
          seatings={seatings.seatings}
          value={time}
          lang={lang}
          offered={info.languages}
          onChange={(chosen) =>
            onTime(
              chosen,
              seatings.seatings!.find((s) => s.arrival_times.includes(chosen))!
                .offer,
            )
          }
        />
      )}
    </Section>
  );
}

function Field(props: React.ComponentProps<"input"> & { label: string }) {
  const { label, ...input } = props;
  return (
    <label className="mb-3 block text-sm">
      <span className="mb-1 block">{label}</span>
      <input
        {...input}
        className="h-10 w-full rounded-md border border-input bg-background px-3 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      />
    </label>
  );
}

function NewBooking({
  api,
  info,
  lang,
  props,
}: {
  api: Api;
  info: RestaurantInfo;
  lang: Language;
  props: WidgetProps;
}) {
  const t = MESSAGES[lang];
  const first = today(info.time_zone);
  const last = lastBookable(first, info);
  const inWindow = (d: string | null | undefined) =>
    d && d >= first && d <= last ? d : null;
  const [party, setParty] = useState(
    Math.min(Math.max(props.party ?? 2, 1), info.largest_online_party),
  );
  const [area, setArea] = useState(
    info.areas.some((a) => a.id === props.area) ? (props.area ?? null) : null,
  );
  const [date, setDate] = useState(inWindow(props.date));
  const [time, setTime] = useState<string | null>(null);
  const [onRequest, setOnRequest] = useState(false);
  const [details, setDetails] = useState({
    name: "",
    email: "",
    phone: "",
    note: "",
  });
  const [turnstile, setTurnstile] = useState<string | null>(null);
  const [check, setCheck] = useState(0);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<{
    booking: GuestBooking;
    manage: string | null;
  } | null>(null);

  const choose =
    <T,>(set: (v: T) => void) =>
    (v: T) => {
      set(v);
      setTime(null);
      setError(null);
    };

  if (done) {
    const manageUrl = done.manage
      ? `${props.server.replace(/\/$/, "")}/book/${encodeURIComponent(props.restaurant)}?lang=${lang}#manage=${done.manage}`
      : null;
    return (
      <div role="status">
        <p className="mb-2 text-lg font-semibold">
          {done.booking.status === "confirmed"
            ? t.confirmed
            : done.booking.status === "pending"
              ? t.pending
              : t.unverified}
        </p>
        <Summary booking={done.booking} info={info} lang={lang} />
        {manageUrl && (
          <p className="mt-4 text-sm">
            <a
              className="font-medium text-primary underline"
              href={manageUrl}
              target="_blank"
              rel="noopener"
            >
              {t.manageLink}
            </a>
            <br />
            <span className="text-muted-foreground">{t.keepLink}</span>
          </p>
        )}
        <Button
          type="button"
          variant="outline"
          className="mt-4"
          onClick={() => setDone(null)}
        >
          {t.bookAgain}
        </Button>
      </div>
    );
  }

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!date || !time) return;
    setSending(true);
    setError(null);
    try {
      const booked = await api.book({
        date,
        arrival: time,
        party_size: party,
        area,
        name: details.name,
        email: details.email,
        phone: details.phone,
        language: lang,
        note: details.note.trim() || null,
        turnstile,
      });
      setDone({ booking: booked.booking, manage: booked.manage_token });
    } catch (err) {
      const code = err instanceof ApiError ? err.code : "internal";
      setError(code);
      if (code === "full" || code === "no_such_arrival") setTime(null);
    } finally {
      // A Turnstile token passes once: get a fresh one for another try.
      setTurnstile(null);
      setCheck((c) => c + 1);
      setSending(false);
    }
  };

  const needsCheck = info.turnstile_site_key !== null;
  const bookingNote = pick(info.booking_note, lang, info.languages);
  const policy = pick(info.cancellation_policy, lang, info.languages);

  return (
    <form onSubmit={submit} noValidate={false}>
      <PartySizePicker
        value={party}
        largest={info.largest_online_party}
        phone={info.phone}
        lang={lang}
        onChange={choose(setParty)}
      />
      <AreaPicker
        info={info}
        value={area}
        lang={lang}
        onChange={choose(setArea)}
      />
      <Calendar
        value={date}
        first={first}
        last={last}
        lang={lang}
        onChange={choose(setDate)}
      />
      <Times
        api={api}
        info={info}
        lang={lang}
        date={date}
        party={party}
        area={area}
        time={time}
        onTime={(chosen, offer) => {
          setTime(chosen);
          setOnRequest(offer === "request");
          setError(null);
        }}
      />
      {/* Next to the times: a refused time is cleared, and the Guest picks again here. */}
      {error && (
        <p role="alert" className="mb-4 text-sm text-destructive">
          {errorMessage(t, error)}
        </p>
      )}
      {date && time && (
        <Section title={t.details}>
          <p className="mb-3 text-sm font-medium">
            {t.summary(
              formatDate(date, lang, {
                weekday: "long",
                day: "numeric",
                month: "long",
              }),
              time,
              t.people(party),
            )}
          </p>
          <Field
            label={t.name}
            required
            autoComplete="name"
            value={details.name}
            onChange={(e) => setDetails({ ...details, name: e.target.value })}
          />
          <Field
            label={t.email}
            type="email"
            required
            autoComplete="email"
            value={details.email}
            onChange={(e) => setDetails({ ...details, email: e.target.value })}
          />
          <Field
            label={t.phone}
            type="tel"
            required
            autoComplete="tel"
            value={details.phone}
            onChange={(e) => setDetails({ ...details, phone: e.target.value })}
          />
          <label className="mb-3 block text-sm">
            <span className="mb-1 block">{t.note}</span>
            <textarea
              maxLength={1000}
              rows={2}
              placeholder={t.notePlaceholder}
              value={details.note}
              onChange={(e) => setDetails({ ...details, note: e.target.value })}
              className="w-full rounded-md border border-input bg-background px-3 py-2 text-base outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            />
          </label>
          {bookingNote && (
            <p className="mb-3 rounded-md bg-muted p-3 text-sm">
              {bookingNote}
            </p>
          )}
          {policy && (
            <p className="mb-3 text-xs text-muted-foreground">
              <strong>{t.cancellationPolicy}</strong> — {policy}
            </p>
          )}
          {needsCheck && (
            <Turnstile
              key={check}
              siteKey={info.turnstile_site_key!}
              language={lang}
              onToken={setTurnstile}
            />
          )}
          <Button
            type="submit"
            className="h-11 w-full"
            disabled={sending || (needsCheck && !turnstile)}
          >
            {sending ? t.booking : onRequest ? t.request : t.book}
          </Button>
        </Section>
      )}
    </form>
  );
}

function Summary({
  booking,
  info,
  lang,
}: {
  booking: GuestBooking;
  info: RestaurantInfo;
  lang: Language;
}) {
  const t = MESSAGES[lang];
  const area = info.areas.find((a) => a.id === booking.area);
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
      <dt className="text-muted-foreground">{info.name}</dt>
      <dd>
        {t.summary(
          formatDate(booking.date, lang, {
            weekday: "long",
            day: "numeric",
            month: "long",
          }),
          booking.arrival,
          t.people(booking.party_size),
        )}
        {area && ` · ${pick(area.name, lang, info.languages)}`}
      </dd>
      <dt className="text-muted-foreground">
        {pick(booking.seating, lang, info.languages)}
      </dt>
      <dd>{t.status[booking.status]}</dd>
    </dl>
  );
}

function ManageBooking({
  api,
  info,
  lang,
  token,
}: {
  api: Api;
  info: RestaurantInfo;
  lang: Language;
  token: string;
}) {
  const t = MESSAGES[lang];
  const [booking, setBooking] = useState<GuestBooking | null>(null);
  const [mode, setMode] = useState<"view" | "change" | "cancel">("view");
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [party, setParty] = useState(2);
  const [date, setDate] = useState<string | null>(null);
  const [time, setTime] = useState<string | null>(null);

  useEffect(() => {
    let gone = false;
    api
      .myBooking(token)
      .then((b) => !gone && setBooking(b))
      .catch(
        (e: unknown) =>
          !gone && setError(e instanceof ApiError ? e.code : "internal"),
      );
    return () => {
      gone = true;
    };
  }, [api, token]);

  if (!booking) {
    return error ? (
      <p role="alert">{errorMessage(t, error)}</p>
    ) : (
      <p className="text-sm text-muted-foreground">{t.loading}</p>
    );
  }

  const run = async (action: () => Promise<GuestBooking>, done: string) => {
    setBusy(true);
    setError(null);
    try {
      setBooking(await action());
      setNotice(done);
      setMode("view");
    } catch (e) {
      setError(e instanceof ApiError ? e.code : "internal");
    } finally {
      setBusy(false);
    }
  };
  const active = ["unverified", "pending", "confirmed"].includes(
    booking.status,
  );
  const first = today(info.time_zone);

  return (
    <div>
      <h2 className="mb-2 text-lg font-semibold">{t.yourBooking}</h2>
      <Summary booking={booking} info={info} lang={lang} />
      {notice && (
        <p role="status" className="mt-3 text-sm font-medium">
          {notice}
        </p>
      )}
      {error && (
        <p role="alert" className="mt-3 text-sm text-destructive">
          {errorMessage(t, error)}
        </p>
      )}

      {booking.status === "unverified" && mode === "view" && (
        <div className="mt-4">
          <Button
            type="button"
            disabled={busy}
            onClick={() => run(() => api.verify(token), t.verified)}
          >
            {t.verify}
          </Button>
        </div>
      )}

      {active && mode === "view" && (
        <div className="mt-4 flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            onClick={() => {
              setParty(booking.party_size);
              setDate(booking.date);
              setTime(booking.arrival);
              setNotice(null);
              setMode("change");
            }}
          >
            {t.change}
          </Button>
          <Button
            type="button"
            variant="destructive"
            onClick={() => setMode("cancel")}
          >
            {t.cancel}
          </Button>
        </div>
      )}

      {mode === "cancel" && (
        <div className="mt-4 rounded-md border p-3">
          <p className="mb-3 text-sm">{t.reallyCancel}</p>
          <div className="flex gap-2">
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              onClick={() => run(() => api.cancel(token), t.cancelled)}
            >
              {t.yesCancel}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={() => setMode("view")}
            >
              {t.keep}
            </Button>
          </div>
        </div>
      )}

      {mode === "change" && (
        <div className="mt-4">
          <PartySizePicker
            value={party}
            largest={info.largest_online_party}
            phone={info.phone}
            lang={lang}
            onChange={(n) => {
              setParty(n);
              setTime(null);
            }}
          />
          <Calendar
            value={date}
            first={first}
            last={lastBookable(first, info)}
            lang={lang}
            onChange={(d) => {
              setDate(d);
              setTime(null);
            }}
          />
          <Times
            api={api}
            info={info}
            lang={lang}
            date={date}
            party={party}
            area={booking.area}
            time={time}
            onTime={(chosen) => setTime(chosen)}
          />
          <div className="flex gap-2">
            <Button
              type="button"
              disabled={busy || !date || !time}
              onClick={() =>
                run(
                  () =>
                    api.change(token, {
                      date: date!,
                      arrival: time!,
                      party_size: party,
                    }),
                  t.changed,
                )
              }
            >
              {t.saveChange}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={() => setMode("view")}
            >
              {t.keep}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
