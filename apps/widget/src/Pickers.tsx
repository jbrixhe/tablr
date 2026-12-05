/**
 * The widget's inline choices: Party Size buttons, Areas, a month calendar and
 * a grid of arrival times. No pop-ups: they would render outside the Shadow
 * DOM, and inline choices are easier on phones and for browser-driving agents.
 */

import { useState } from "react";
import { Button } from "@tablr/ui/components/button";
import { cn } from "@tablr/ui/lib/utils";
import type { RestaurantInfo, SeatingChoice } from "./api";
import {
  addDays,
  formatDate,
  monthGrid,
  monthStart,
  weekdayNames,
} from "./dates";
import { MESSAGES, pick, type Language } from "./i18n";

export function Section({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <fieldset className="mb-5 min-w-0">
      <legend className="mb-2 text-sm font-semibold">{title}</legend>
      {children}
    </fieldset>
  );
}

function Choice({
  selected,
  className,
  ...props
}: React.ComponentProps<typeof Button> & { selected: boolean }) {
  return (
    <Button
      type="button"
      variant={selected ? "default" : "outline"}
      aria-pressed={selected}
      className={cn("h-10", className)}
      {...props}
    />
  );
}

/** 1 to 8 as buttons; a stepper above that, up to the largest online party. */
export function PartySizePicker({
  value,
  largest,
  phone,
  lang,
  onChange,
}: {
  value: number;
  largest: number;
  phone: string | null;
  lang: Language;
  onChange: (n: number) => void;
}) {
  const t = MESSAGES[lang];
  const buttons = Math.min(largest, 8);
  const [more, setMore] = useState(value > buttons);
  return (
    <Section title={t.partySize}>
      <div className="grid grid-cols-5 gap-2 sm:grid-cols-9">
        {Array.from({ length: buttons }, (_, i) => i + 1).map((n) => (
          <Choice
            key={n}
            selected={!more && value === n}
            aria-label={t.people(n)}
            onClick={() => {
              setMore(false);
              onChange(n);
            }}
          >
            {n}
          </Choice>
        ))}
        {largest > buttons && (
          <Choice
            selected={more}
            onClick={() => {
              setMore(true);
              onChange(Math.max(value, buttons + 1));
            }}
          >
            {buttons + 1}+
          </Choice>
        )}
      </div>
      {more && (
        <div className="mt-2 flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            className="h-10 w-10"
            aria-label="−"
            disabled={value <= buttons + 1}
            onClick={() => onChange(value - 1)}
          >
            −
          </Button>
          <span className="min-w-24 text-center" aria-live="polite">
            {t.people(value)}
          </span>
          <Button
            type="button"
            variant="outline"
            className="h-10 w-10"
            aria-label="+"
            disabled={value >= largest}
            onClick={() => onChange(value + 1)}
          >
            +
          </Button>
        </div>
      )}
      <p className="mt-2 text-xs text-muted-foreground">
        {t.largerGroups(largest, phone)}
      </p>
    </Section>
  );
}

export function AreaPicker({
  info,
  value,
  lang,
  onChange,
}: {
  info: RestaurantInfo;
  value: string | null;
  lang: Language;
  onChange: (area: string | null) => void;
}) {
  if (info.areas.length < 2) return null;
  const t = MESSAGES[lang];
  return (
    <Section title={t.area}>
      <div className="flex flex-wrap gap-2">
        <Choice selected={value === null} onClick={() => onChange(null)}>
          {t.noPreference}
        </Choice>
        {info.areas.map((a) => (
          <Choice
            key={a.id}
            selected={value === a.id}
            onClick={() => onChange(a.id)}
          >
            {pick(a.name, lang, info.languages)}
          </Choice>
        ))}
      </div>
    </Section>
  );
}

/** A month at a time, from `first` to `last` (inclusive). */
export function Calendar({
  value,
  first,
  last,
  lang,
  onChange,
}: {
  value: string | null;
  first: string;
  last: string;
  lang: Language;
  onChange: (date: string) => void;
}) {
  const t = MESSAGES[lang];
  const [month, setMonth] = useState(monthStart(value ?? first));
  const canGoBack = month > monthStart(first);
  const canGoOn = monthStart(month, 1) <= last;
  return (
    <Section title={t.date}>
      <div className="mb-2 flex items-center justify-between">
        <Button
          type="button"
          variant="ghost"
          className="h-9 w-9"
          aria-label={t.previousMonth}
          disabled={!canGoBack}
          onClick={() => setMonth(monthStart(month, -1))}
        >
          ‹
        </Button>
        <span className="font-medium capitalize" aria-live="polite">
          {formatDate(month, lang, { month: "long", year: "numeric" })}
        </span>
        <Button
          type="button"
          variant="ghost"
          className="h-9 w-9"
          aria-label={t.nextMonth}
          disabled={!canGoOn}
          onClick={() => setMonth(monthStart(month, 1))}
        >
          ›
        </Button>
      </div>
      <div className="grid grid-cols-7 gap-1 text-center" role="grid">
        {weekdayNames(lang).map((d) => (
          <div
            key={d}
            className="text-xs text-muted-foreground"
            role="columnheader"
          >
            {d}
          </div>
        ))}
        {monthGrid(month).map((day, i) =>
          day === null ? (
            <div key={`pad-${i}`} />
          ) : (
            <Choice
              key={day}
              selected={value === day}
              disabled={day < first || day > last}
              aria-label={formatDate(day, lang, {
                weekday: "long",
                day: "numeric",
                month: "long",
              })}
              className="h-10 px-0"
              onClick={() => onChange(day)}
            >
              {Number(day.slice(8))}
            </Choice>
          ),
        )}
      </div>
    </Section>
  );
}

/** Each Seating's arrival times; full Seatings say so. */
export function TimePicker({
  seatings,
  value,
  lang,
  offered,
  onChange,
}: {
  seatings: SeatingChoice[];
  value: string | null;
  lang: Language;
  offered: string[];
  onChange: (time: string) => void;
}) {
  const t = MESSAGES[lang];
  if (seatings.length === 0)
    return <p className="text-sm text-muted-foreground">{t.closed}</p>;
  return (
    <div className="space-y-4">
      {seatings.map((s) => (
        <div key={s.arrival_times[0] ?? pick(s.name, lang, offered)}>
          <p className="mb-2 text-sm">
            {pick(s.name, lang, offered)}
            {s.offer === "full" && (
              <span className="ml-2 text-muted-foreground">— {t.full}</span>
            )}
          </p>
          {s.offer !== "full" && (
            <div className="grid grid-cols-4 gap-2 sm:grid-cols-6">
              {s.arrival_times.map((time) => (
                <Choice
                  key={time}
                  selected={value === time}
                  onClick={() => onChange(time)}
                >
                  {time}
                </Choice>
              ))}
            </div>
          )}
          {s.offer === "request" && (
            <p className="mt-2 text-xs text-muted-foreground">{t.onRequest}</p>
          )}
        </div>
      ))}
    </div>
  );
}

/** The last day Guests may book: today plus the Booking Window. */
export function lastBookable(today: string, info: RestaurantInfo): string {
  return addDays(today, info.booking_window_days);
}
