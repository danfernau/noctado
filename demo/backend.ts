/**
 * Stands in for the Rust side, so that the interface runs in a browser with invented messages:
 * `pnpm demo`. Nothing is read or sent. `?still` shows the end of the story at once, `?lang=de` German.
 */
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Past, Read, Schedule, Status, Todo, View } from "../src/api";
import { isoDay } from "../src/format";
import { type Language, setLanguage, t } from "../src/i18n";

const query = new URLSearchParams(location.search);
const still = query.has("still");
const ofBrowser: Language = navigator.language.startsWith("de") ? "de" : "en";
let choice: Language | null = query.get("lang") === "de" ? "de" : query.get("lang") === "en" ? "en" : null;
// The invented messages keep the language they began with, as real ones would.
setLanguage(choice ?? ofBrowser);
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

const room = entry(t("Raum für den Workshop buchen", "Book a room for the workshop"), chat("Mira Vogt", t("buchst du uns noch einen Raum für den Workshop?", "could you book us a room for the workshop?"), { due: inDays(8) }));

const todos: Entry[] = [
  entry(t("Folien überarbeiten", "Revise the slides"), mail("Tom Brandt", t("Kannst du die Folien bis heute Abend noch überarbeiten?", "Could you revise the slides by tonight?"), { due: inDays(0), time: "17:00" })),
  entry(t("Wochenbericht schreiben", "Write the weekly report"), { due: inDays(1), repeat: "week" }),
  room,
  entry(t("Keller aufräumen", "Tidy up the basement")),
  entry(t("Unterschriebener Vertrag von Nils", "Signed contract from Nils"), mail("Nils Arendt", t("Schickst du mir den unterschriebenen Vertrag bis nächste Woche?", "Can you send me the signed contract by next week?"), { kind: "waiting", due: inDays(5) })),
  entry(t("Teilnehmerliste schicken", "Send the list of participants"), mail("Mira Vogt", t("Schick mir bitte die Teilnehmerliste.", "Please send me the list of participants."), { status: "done", closed_at: now() - 7200 })),
];

/** What comes in while you watch. */
const story: { after: number; run: () => void }[] = [
  {
    after: 1800,
    run: () => todos.push(entry(t("Angebot an Jana schicken", "Send the offer to Jana"), mail("Jana Keller", t("Kannst du mir das Angebot bis übermorgen schicken?", "Can you send me the offer by the day after tomorrow?"), { status: "suggested", due: inDays(2) }))),
  },
  {
    after: 2200,
    run: () => todos.push(entry(t("Luca für Staging freischalten", "Unlock Luca for staging"), chat("Tom Brandt", t("kannst du Luca heute noch für Staging freischalten?", "could you unlock Luca for staging today?"), { status: "suggested", due: inDays(0) }))),
  },
  {
    after: 2200,
    run: () => todos.push(entry(t("Entwurf durchsehen", "Go through the draft"), mail("Sarah Lind", t("Ich schau mir den Entwurf morgen an.", "I'll look at the draft tomorrow."), { status: "suggested", kind: "promised", due: inDays(1) }))),
  },
  {
    after: 2400,
    run: () => {
      if (room.status === "open") room.settled = t("Raum 3 ist gebucht, Einladung ist raus.", "Room 3 is booked, the invitation is out.");
    },
  },
];

const messages = (): Read[] => {
  const read = (id: number, author: string, subject: string, ago: number, o: Partial<Read> = {}): Read => ({
    id, author, subject, snippet: "", source: "mail", sent_at: now() - ago, mine: false, state: "done", todos: [], link: true, ...o,
  });
  return [
    read(1, "Jana Keller", t("Angebot", "Offer"), 240, { todos: [t("Angebot an Jana schicken", "Send the offer to Jana")] }),
    read(2, "Tom Brandt", "", 900, { source: "teams", snippet: t("kannst du Luca heute noch für Staging freischalten?", "could you unlock Luca for staging today?"), todos: [t("Luca für Staging freischalten", "Unlock Luca for staging")] }),
    read(3, "Sarah Lind", t("Re: Entwurf", "Re: Draft"), 1900, { mine: true, todos: [t("Entwurf durchsehen", "Go through the draft")] }),
    read(4, "Ben Ortner", t("Danke für gestern", "Thanks for yesterday"), 5400),
    read(5, t("Möbelhaus", "Furniture store"), t("Nur heute: 20 % auf alles", "Today only: 20% off everything"), 9000, { state: "skipped" }),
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
  language: choice ?? ofBrowser,
  language_choice: choice,
  remind_at: "09:00",
  remind_before: 0,
  version: "0.1.0",
  updates: false,
  live: {
    downloading: null, model_error: null, connecting: null, outlook_error: null, teams_error: null, mail_error: null,
    busy: false, error: null, checked_at: now(), update: null, updating: false, update_error: null,
  },
});

type Args = { id: number; status: Status; title: string; schedule: Schedule; due: string | null; no: boolean; query: string; done: boolean; text: string; language: Language | null };

function answer(cmd: string, a: Args): unknown {
  const todo = todos.find((x) => x.id === a.id);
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
      if (todo) Object.assign(todo, { status: a.status, closed_at: a.status === "done" || a.status === "dismissed" ? now() : null });
      break;
    case "rename_todo":
      if (todo) todo.title = a.title;
      break;
    case "set_schedule":
      if (todo) Object.assign(todo, a.schedule);
      break;
    case "postpone":
      if (todo) todo.due = a.due;
      break;
    case "set_language":
      choice = a.language;
      break;
    case "decline_done":
      if (todo) todo.declined = a.no;
      break;
    case "reopen_todo":
      if (todo) Object.assign(todo, { status: "open", closed_at: null });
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
