import { expect, test } from "vitest";
import type { Todo } from "./api";
import { groups, nextMonday, tomorrow } from "./groups";

const todo = (id: number, due: string | null, more: Partial<Todo> = {}): Todo => ({
  id, due, title: "A", quote: "", status: "open", kind: "asked", settled: null, author: "", source: "typed", url: "", also: [], time: null, repeat: null, before: null, ...more,
});
const names = (dues: (string | null)[], now: Date) =>
  groups(dues.map((d, i) => todo(i, d)), now).map((g) => [g.name, g.todos.length]);

test("days fall into the week they belong to", () => {
  const wednesday = new Date(2026, 11, 23, 23, 30);
  expect(names(["2026-12-22", "2026-12-23", "2026-12-24", "2026-12-25", "2026-12-27", "2026-12-28", "2027-01-03", "2027-01-04", null], wednesday)).toEqual([
    ["overdue", 1], ["today", 1], ["tomorrow", 1], ["week", 2], ["nextWeek", 2], ["later", 1], ["undated", 1],
  ]);
});

test("on Sunday tomorrow is Monday and this week is over", () => {
  const sunday = new Date(2026, 11, 27, 12);
  expect(names(["2026-12-28", "2026-12-29", "2027-01-03", "2027-01-04"], sunday)).toEqual([["tomorrow", 1], ["nextWeek", 2], ["later", 1]]);
  expect(nextMonday(sunday)).toBe("2026-12-28");
  expect(nextMonday(new Date(2026, 11, 28))).toBe("2027-01-04");
  expect(tomorrow(new Date(2026, 11, 31, 23, 59))).toBe("2027-01-01");
});

test("suggestions come first, then waiting, and what seems done last", () => {
  const got = groups([
    todo(1, "2026-12-23", { kind: "waiting" }),
    todo(2, null),
    todo(3, null, { status: "suggested" }),
    todo(4, null, { status: "suggested", settled: "ist raus" }),
  ], new Date(2026, 11, 23));
  expect(got.map((g) => g.name)).toEqual(["suggested", "undated", "waiting", "done"]);
});
