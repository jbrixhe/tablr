/** Calendar dates as `YYYY-MM-DD` strings, in the Restaurant's time zone. */

/** Today where the Restaurant is. */
export function today(timeZone: string, now: Date = new Date()): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone }).format(now);
}

function toUtc(date: string): Date {
  return new Date(`${date}T00:00:00Z`);
}

function fromUtc(d: Date): string {
  return d.toISOString().slice(0, 10);
}

export function addDays(date: string, days: number): string {
  const d = toUtc(date);
  d.setUTCDate(d.getUTCDate() + days);
  return fromUtc(d);
}

/** The first day of the month `date` is in, moved by `months`. */
export function monthStart(date: string, months = 0): string {
  const d = toUtc(date);
  return fromUtc(
    new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + months, 1)),
  );
}

/** The days to show for the month starting `first`: whole weeks, Monday first; `null` pads. */
export function monthGrid(first: string): (string | null)[] {
  const d = toUtc(first);
  const pad = (d.getUTCDay() + 6) % 7;
  const days = new Date(
    Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0),
  ).getUTCDate();
  const cells: (string | null)[] = Array(pad).fill(null);
  for (let i = 0; i < days; i++) cells.push(addDays(first, i));
  while (cells.length % 7) cells.push(null);
  return cells;
}

export function formatDate(
  date: string,
  lang: string,
  options: Intl.DateTimeFormatOptions,
): string {
  return new Intl.DateTimeFormat(lang, { ...options, timeZone: "UTC" }).format(
    toUtc(date),
  );
}

/** Monday to Sunday, short, in `lang`. */
export function weekdayNames(lang: string): string[] {
  // 2024-01-01 was a Monday.
  return Array.from({ length: 7 }, (_, i) =>
    formatDate(addDays("2024-01-01", i), lang, { weekday: "short" }),
  );
}
