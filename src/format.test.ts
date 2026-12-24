import { afterEach, expect, test } from "vitest";
import { agoLabel, dueLabel, gb, isoDay, leftLabel, rowLabel, scheduleLabel } from "./format";
import { setLanguage } from "./i18n";

const now = new Date(2026, 11, 22, 23, 30);
afterEach(() => setLanguage("de"));

test("due dates read like speech", () => {
  expect(dueLabel(null, now)).toBe("");
  expect(dueLabel("2026-12-21", now)).toBe("Überfällig");
  expect(dueLabel("2026-12-22", now)).toBe("Heute");
  expect(dueLabel("2026-12-23", now)).toBe("Morgen");
  expect(dueLabel("2026-12-28", now)).toBe("Mo");
  expect(dueLabel("2026-12-29", now)).toBe("29. Dez.");
});

test("clock change does not shift a day", () => {
  expect(dueLabel("2026-03-30", new Date(2026, 2, 29, 0, 30))).toBe("Morgen");
  expect(dueLabel("2026-10-26", new Date(2026, 9, 25, 0, 30))).toBe("Morgen");
});

test("date, time and rhythm in one line", () => {
  expect(scheduleLabel({ due: null, time: null, repeat: null }, now)).toBe("");
  expect(scheduleLabel({ due: "2026-12-23", time: "14:00", repeat: null }, now)).toBe("Morgen 14:00");
  expect(scheduleLabel({ due: "2026-12-28", time: null, repeat: "week" }, now)).toBe("Mo, wöchentlich");
});

test("rows do not repeat their heading", () => {
  const s = { due: "2026-12-22", time: "14:00", repeat: "week" as const };
  expect(rowLabel(s, "today", now)).toBe("14:00, wöchentlich");
  expect(rowLabel({ ...s, due: "2026-12-20" }, "overdue", now)).toBe("20. Dez.");
  expect(rowLabel(s, "suggested", now)).toBe("Heute 14:00, wöchentlich");
});

test("the day is local, also late in the evening", () => {
  expect(isoDay(now)).toBe("2026-12-22");
});

test("time since last check", () => {
  expect(agoLabel(1000, 1_030_000)).toBe("gerade eben");
  expect(agoLabel(1000, 1_120_000)).toBe("vor 2 min");
  expect(agoLabel(1000, 8_300_000)).toBe("vor 2 h");
  expect(agoLabel(0, 86_400_000)).toBe("vor 1 Tag");
  expect(agoLabel(0, 3 * 86_400_000)).toBe("vor 3 Tagen");
});

test("time left of the download", () => {
  const start = { at: 0, bytes: 1000 };
  expect(leftLabel(start, 2000, 4000, 3000)).toBe("");
  expect(leftLabel(start, 1000, 4000, 60_000)).toBe("");
  expect(leftLabel(start, 2000, 4000, 60_000)).toBe(", noch etwa 2 min");
  expect(leftLabel(start, 3900, 4000, 60_000)).toBe(", noch unter 1 min");
});

test("the same in English", () => {
  setLanguage("en");
  expect(dueLabel("2026-12-21", now)).toBe("Overdue");
  expect(dueLabel("2026-12-29", now)).toBe("29 Dec");
  expect(scheduleLabel({ due: "2026-12-28", time: "14:00", repeat: "week" }, now)).toBe("Mon 14:00, weekly");
  expect(rowLabel({ due: "2026-12-20", time: null, repeat: null }, "overdue", now)).toBe("20 Dec");
  expect(agoLabel(0, 86_400_000)).toBe("1 day ago");
  expect(leftLabel({ at: 0, bytes: 1000 }, 2000, 4000, 60_000)).toBe(", about 2 min left");
  expect(gb(3_032_091_584)).toBe("3.0");
});
