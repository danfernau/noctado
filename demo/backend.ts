/**
 * Stands in for the Rust side, so that the interface runs in a browser with invented messages:
 * `pnpm demo`. Nothing is read or sent. `?still` shows the end of the story at once.
 */
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Past, Read, Schedule, Status, Todo, View } from "../src/api";
import { isoDay } from "../src/format";

const still = new URLSearchParams(location.search).has("still");
const now = () => Date.now() / 1000;
const inDays = (n: number) => {
  const d = new Date();
  return isoDay(new Date(d.getFullYear(), d.getMonth(), d.getDate() + n));
};

type Entry = Omit<Todo, "status"> & { status: Status; closed_at: number | null; declined?: boolean };

let last = 0;
const entry = (title: string, o: Partial<Entry> = {}): Entry => ({
  id: ++last,
  title,
  due: null,
  time: null,
  repeat: null,
  before: null,
  quote: title,
  status: "open",
  kind: "asked",
  settled: null,
  author: "",
  source: "typed",
  url: "",
  also: [],
  closed_at: null,
  ...o,
});
const mail = (author: string, quote: string, o: Partial<Entry> = {}): Partial<Entry> => ({ author, quote, source: "mail", url: "message://demo", ...o });
const chat = (author: string, quote: string, o: Partial<Entry> = {}) => mail(author, quote, { source: "teams", ...o });

const todos: Entry[] = [
  entry("Folien überarbeiten", mail("Tom Brandt", "Kannst du die Folien bis heute Abend noch überarbeiten?", { due: inDays(0), time: "17:00" })),
  entry("Wochenbericht schreiben", { due: inDays(1), repeat: "week" }),
  entry("Raum für den Workshop buchen", chat("Mira Vogt", "buchst du uns noch einen Raum für den Workshop?", { due: inDays(8) })),
  entry("Keller aufräumen"),
  entry("Unterschriebener Vertrag von Nils", mail("Nils Arendt", "Schickst du mir den unterschriebenen Vertrag bis nächste Woche?", { kind: "waiting", due: inDays(5) })),
  entry("Teilnehmerliste schicken", mail("Mira Vogt", "Schick mir bitte die Teilnehmerliste.", { status: "done", closed_at: now() - 7200 })),
];

/** What comes in while you watch. */
const story: { after: number; run: () => void }[] = [
  {
    after: 1800,
    run: () => todos.push(entry("Angebot an Jana schicken", mail("Jana Keller", "Kannst du mir das Angebot bis übermorgen schicken?", { status: "suggested", due: inDays(2) }))),
  },
  {
    after: 2200,
    run: () => todos.push(entry("Luca für Staging freischalten", chat("Tom Brandt", "kannst du Luca heute noch für Staging freischalten?", { status: "suggested", due: inDays(0) }))),
  },
  {
    after: 2200,
    run: () => todos.push(entry("Entwurf durchsehen", mail("Sarah Lind", "Ich schau mir den Entwurf morgen an.", { status: "suggested", kind: "promised", due: inDays(1) }))),
  },
  {
    after: 2400,
    run: () => {
      const t = todos.find((x) => x.title.startsWith("Raum für"));
      if (t?.status === "open") t.settled = "Raum 3 ist gebucht, Einladung ist raus.";
    },
  },
];

const messages = (): Read[] => {
  const read = (id: number, author: string, subject: string, ago: number, o: Partial<Read> = {}): Read => ({
    id, author, subject, snippet: "", source: "mail", sent_at: now() - ago, mine: false, state: "done", todos: [], link: true, ...o,
  });
  return [
    read(1, "Jana Keller", "Angebot", 240, { todos: ["Angebot an Jana schicken"] }),
    read(2, "Tom Brandt", "", 900, { source: "teams", snippet: "kannst du Luca heute noch für Staging freischalten?", todos: ["Luca für Staging freischalten"] }),
    read(3, "Sarah Lind", "Re: Entwurf", 1900, { mine: true, todos: ["Entwurf durchsehen"] }),
    read(4, "Ben Ortner", "Danke für gestern", 5400),
    read(5, "Möbelhaus", "Nur heute: 20 % auf alles", 9000, { state: "skipped" }),
  ];
};

const view = (): View => ({
  todos: todos.filter((t): t is Entry & Todo => t.status === "open" || t.status === "suggested").map((t) => (t.declined ? { ...t, settled: null } : t)),
  waiting: 0,
  failed: 0,
  model_ready: true,
  model_size: 3_032_091_584,
  client_id: null,
  account: null,
  apple_mail: true,
  teams: "demo@firma.de",
  speech: false,
  welcome: false,
  remind_at: "09:00",
  remind_before: 0,
  version: "0.1.0",
  updates: false,
  live: {
    downloading: null, model_error: null, connecting: null, outlook_error: null, teams_error: null, mail_error: null,
    busy: false, error: null, checked_at: now(), update: null, updating: false, update_error: null,
  },
});

type Args = { id: number; status: Status; title: string; schedule: Schedule; due: string | null; no: boolean; query: string; done: boolean; text: string };

function answer(cmd: string, a: Args): unknown {
  const t = todos.find((x) => x.id === a.id);
  switch (cmd) {
    case "view":
      return view();
    case "past_todos":
      return todos
        .filter((x) => (a.query ? x.title.toLowerCase().includes(a.query.toLowerCase()) : x.status === "done" || (!a.done && x.status === "dismissed")))
        .map((x): Past => ({ id: x.id, title: x.title, status: x.status, author: x.author, source: x.source, closed_at: x.closed_at }));
    case "read_log":
      return {
        messages: messages().filter((m) => `${m.author} ${m.subject} ${m.snippet}`.toLowerCase().includes(a.query.toLowerCase())),
        quality: [],
      };
    case "add_todo":
      todos.push(entry(a.text));
      return last;
    case "set_status":
      if (t) Object.assign(t, { status: a.status, closed_at: a.status === "done" || a.status === "dismissed" ? now() : null });
      break;
    case "rename_todo":
      if (t) t.title = a.title;
      break;
    case "set_schedule":
      if (t) Object.assign(t, a.schedule);
      break;
    case "postpone":
      if (t) t.due = a.due;
      break;
    case "decline_done":
      if (t) t.declined = a.no;
      break;
    case "reopen_todo":
      if (t) Object.assign(t, { status: "open", closed_at: null });
      break;
    default:
      return null;
  }
  return null;
}

const READS = ["view", "past_todos", "read_log"];

mockWindows("main");
mockIPC(
  (cmd, args) => {
    const result = answer(cmd, args as Args);
    if (!READS.includes(cmd)) void emit("changed");
    return result;
  },
  { shouldMockEvents: true },
);

if (still) for (const s of story) s.run();
else
  void (async () => {
    for (const s of story) {
      await new Promise((r) => setTimeout(r, s.after));
      s.run();
      await emit("changed");
    }
  })();
