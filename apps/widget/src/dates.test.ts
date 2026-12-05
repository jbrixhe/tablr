import { describe, expect, it } from "vitest";
import { addDays, monthGrid, monthStart, today, weekdayNames } from "./dates";

describe("dates", () => {
  it("knows today in the Restaurant's time zone", () => {
    // 23:30 UTC on 31 December is already New Year in Brussels.
    const now = new Date("2026-12-31T23:30:00Z");
    expect(today("Europe/Brussels", now)).toBe("2027-01-01");
    expect(today("America/New_York", now)).toBe("2026-12-31");
  });

  it("adds days across months and years", () => {
    expect(addDays("2026-12-30", 3)).toBe("2027-01-02");
    expect(monthStart("2026-12-18", 1)).toBe("2027-01-01");
  });

  it("lays a month out in Monday-first weeks", () => {
    // December 2026 starts on a Tuesday.
    const grid = monthGrid("2026-12-01");
    expect(grid.slice(0, 2)).toEqual([null, "2026-12-01"]);
    expect(grid.length % 7).toBe(0);
    expect(grid.filter(Boolean)).toHaveLength(31);
  });

  it("names the weekdays in the Guest's language", () => {
    expect(weekdayNames("en")[0]).toBe("Mon");
    expect(weekdayNames("fr")[6]).toMatch(/^dim/);
  });
});
