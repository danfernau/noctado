# Nox

Mac-App, die im Hintergrund Mails liest und daraus To-dos vorschlägt. Das Sprachmodell läuft lokal, Inhalte verlassen den Mac nicht.

## Entwickeln

Braucht Rust, Node, pnpm, Xcode 26 oder neuer und einen Mac mit Apple Silicon.

```sh
pnpm install
scripts/fetch-llama.sh        # llama.cpp, einmalig
pnpm tauri dev                # NOX_DATA_DIR=/pfad trennt Testdaten ab
pnpm tauri build --ci         # .dmg in src-tauri/target/release/bundle/dmg
```

**Update auf dem eigenen Mac:** `pnpm update-app` baut Nox, beendet die laufende App, ersetzt sie in „Programme“ und startet sie neu. Daten und Modell bleiben. Signiert mit dem eigenen „Apple Development“-Zertifikat, damit macOS Erlaubnisse behält. Gesperrte Zertifikate überspringt das Skript, sonst stuft macOS die App als Schadsoftware ein. Diese Version enthält die Apple-ID-Adresse, also nicht weitergeben.

Das `.dmg` ist nur ad hoc signiert: läuft auf dem Mac, auf dem es gebaut wurde. Heruntergeladen blockt macOS es zunächst (Systemeinstellungen → Datenschutz & Sicherheit → Dennoch öffnen). Zum Verteilen braucht es ein „Developer ID“-Zertifikat und Notarisierung ([Anleitung](https://v2.tauri.app/distribute/sign/macos/)).

Tests: `pnpm test` und `cargo test` in `src-tauri`.

## Einführung

Beim ersten Start erklären drei kurze Schritte (`src/Welcome.tsx`), was Nox tut, laden das Modell und verbinden Apple Mail. Danach zeigt ein zunehmender Mond (`src/Moon.tsx`) den echten Fortschritt von Download und erstem Lesen. Erneut ansehen: Einstellungen → „Einführung ansehen“.

## Eigene To-dos

`N` tippen, `S` sprechen, `↵` sichern, `Esc` verwerfen. Das To-do steht sofort in der Liste, das Modell ergänzt danach das Datum. Gesprochenes wird zusätzlich geglättet und bei mehreren Aufgaben getrennt, Getipptes bleibt wörtlich.

Sprache wird mit dem Modell erkannt, das macOS ab Version 26 mitbringt (`src-tauri/speech/main.swift`, gebaut von `build.rs`). Auf älteren Systemen fehlt der Knopf. Audio wird nicht gespeichert. Test ohne Mikrofon: `src-tauri/binaries/speech/nox-speech file aufnahme.wav`.

## Datum, Wiederholung, Erinnerung

`D` setzt Datum, Uhrzeit, Wiederholung und Vorab-Erinnerung. Ein Klick in den Text rechts ändert ihn (`↵` sichert, `Esc` verwirft). Was du änderst, überschreibt das Modell nicht mehr.

- **Wiederholung:** täglich, werktags, wöchentlich, monatlich, jährlich, immer im festen Rhythmus. „Erledigt“ legt den nächsten Termin an, `Z` nimmt ihn zurück. Verpasste Termine werden übersprungen. Beenden: Wiederholen auf „nie“.
- **Erkennung:** auch aus Notizen, Mails und Chats („jeden Montag“). Das Modell findet die Stelle, `src-tauri/src/repeat.rs` liest den Rhythmus aus den echten Worten. Andere Rhythmen, z. B. alle zwei Wochen, werden nicht übernommen.
- **Erinnerung:** nur für angenommene To-dos, zur Uhrzeit oder zur üblichen Zeit aus den Einstellungen (9:00), auf Wunsch zusätzlich vorab. Klick öffnet das To-do. Nox muss laufen, das Fenster darf zu sein. Verpasstes kommt nach Ruhezustand oder Neustart nach.
- Kommt nichts an: Einstellungen → „Test senden“, dann Systemeinstellungen → Mitteilungen → Nox. Bei `pnpm tauri dev` laufen Mitteilungen unter „Terminal“.

## Liste nach Tagen

Überfällig, Heute, Morgen, Diese Woche, Nächste Woche, Später, Ohne Datum. Wochen beginnen am Montag. `M` verschiebt auf morgen, `W` auf nächsten Montag, bei Regelmäßigem nur diesen einen Termin.

## Erledigtes erkennen

Nox liest auch, was du selbst schreibst: gesendete Mails und eigene Zeilen in Teams.

- **„Erledigt?“:** Sagt eine spätere Nachricht im selben Verlauf, dass ein To-do erledigt ist, fragt Nox mit Zitat nach. `↵` erledigt, `X` lässt es offen. Von selbst hakt Nox nie etwas ab. Im Zweifel fragt es nicht (`src-tauri/src/settle.rs`).
- **Zusagen:** „Ich schicke dir das bis Freitag“ wird als To-do vorgeschlagen.
- **Warte auf:** „Kannst du mir den Vertrag schicken?“ wird vorgeschlagen und landet unten in der Liste. Ohne Frist erinnert Nox nach drei Werktagen ans Nachfragen (`src-tauri/src/outgoing.rs`).
- Verglichen wird nur innerhalb eines Verlaufs. Wer auf einem anderen Weg antwortet, hakt selbst ab.

## Suchen, Erledigtes, Gelesenes

`⌘F` oder die Uhr oben rechts. „Erledigt“ holt To-dos zurück und durchsucht alle. „Gelesen“ zeigt, was Nox aus jeder Nachricht gemacht hat, macht aus Übersehenem ein To-do und liest Fehlgeschlagenes erneut. Oben steht, wie oft die Vorschläge der letzten 30 Tage richtig waren.

## Keine doppelten To-dos

- Dieselbe Mail aus zwei Quellen (Apple Mail und Outlook) zählt einmal, erkannt an ihrer Message-ID.
- Jedes neue To-do vergleicht das Modell mit der Liste (`src-tauri/src/same.rs`). Ist es dieselbe Aufgabe, hängt es rechts unter dem vorhandenen, „Als eigenes To-do“ trennt es wieder.
- Im Zweifel bleibt es doppelt, damit nichts verloren geht. Zwei verschiedene Daten sind immer zwei To-dos. Erledigtes und Verworfenes wird nur im selben Mail-Verlauf verglichen.

## Apple Mail

Standardweg, ohne Registrierung: Nox fragt das laufende Mail-Programm per AppleScript nach den Posteingängen und Gesendet-Ordnern aller Konten, beim ersten Mal die letzten 24 Stunden. macOS fragt einmal um Erlaubnis, nach jedem neuen ad hoc signierten Build erneut. Ist Mail geschlossen, wartet Nox.

`cargo test --lib real_mail -- --ignored --nocapture` prüft den Abruf am echten Postfach und gibt nur Zahlen aus.

## Teams

Einzel-, Gruppen- und Besprechungschats, keine Kanäle. Beim ersten Mal die letzten 24 Stunden, danach alle zwei Minuten Neues. Neue Zeilen eines Chats liest das Modell zusammen, die letzten sechs davor als Zusammenhang. Aus eigenen Zeilen werden nur Zusagen und „Warte auf“.

Braucht eine Anwendungs-ID (nächster Abschnitt) mit `Chat.Read`. Nur Firmenkonten, private Microsoft-Konten unterstützt die Schnittstelle nicht.

## Anwendungs-ID für Teams und Outlook

Eine ID reicht für beide, die Anmeldung ist getrennt: Teams bekommt nie Zugriff auf Mails und umgekehrt. Einmal pro Organisation im [Entra Admin Center](https://entra.microsoft.com) unter App-Registrierungen:

1. **Neue Registrierung**, Unterstützte Kontotypen **Mehrere Entra ID-Mandanten**. Bei „Nur einzelner Mandant“ schlägt die Anmeldung fehl.
2. Verwalten → **Authentifizierung** → Umleitungs-URI hinzufügen → Plattform für Mobil- und Desktopanwendungen (nicht „Web“), eigene URI `http://localhost`. Kein Geheimnis anlegen.
3. Verwalten → **API-Berechtigungen**, Microsoft Graph, delegiert: `User.Read`, `offline_access`, dazu `Chat.Read` für Teams und `Mail.Read` für Outlook. Nach Microsofts Standardrichtlinie muss ein Admin beides freigeben: **Administratorzustimmung erteilen**.
4. Übersicht → **Anwendungs-ID (Client-ID)** kopieren und in Nox eintragen. Nicht die Verzeichnis-ID.

## Modell messen

```sh
cd src-tauri
cargo run --example eval -- binaries/llama/llama-server <modell.gguf> ../eval/synthetic.jsonl
```

Chats: dasselbe mit `../eval/chats-4.jsonl`.

Erkennung doppelter To-dos: `cargo run --example duplicates -- binaries/llama/llama-server <modell.gguf> ../eval/duplicates-6.json`

Erledigtes, Zusagen und „Warte auf“: `cargo run --example replies -- binaries/llama/llama-server <modell.gguf> ../eval/settle-4.jsonl`, ebenso `outgoing-3.jsonl`.

Eigene Entscheidungen als Testfälle, nur lokal: `cargo run --example export -- ~/Library/Application\ Support/com.nox.desktop/nox.db ../eval/real.jsonl`, danach `eval` damit starten. Die Datei enthält echte Nachrichten. Nachrichten ohne To-do gelten als richtig erkannt.

Alles andere in `eval/` ist erfunden. Echte Nachrichten im selben Format nach `eval/real.jsonl`, die Datei ist von Git ausgeschlossen.

## Aufbau

- `src-tauri/src/pipeline.rs`: Schleife: abholen, lesen, aufräumen, warten
- `src-tauri/src/connectors/`: ein Modul pro Quelle
- `src-tauri/src/extract.rs`: Prompt, Schema und Prüfung der Modellantwort
- `src-tauri/src/same.rs`: erkennt dieselbe Aufgabe in anderen Worten
- `src-tauri/src/settle.rs`: erkennt, dass etwas erledigt ist
- `src-tauri/src/outgoing.rs`: Zusagen und „Warte auf“ aus eigenen Nachrichten
- `src-tauri/src/history.rs`: Suche, Gelesenes, Trefferquote
- `src-tauri/src/remind.rs`: Mitteilungen, wenn etwas fällig ist
- `src/`: Oberfläche, ohne Zugriff auf Netz oder Tokens

## Lizenz

[MIT](LICENSE). Andere Lizenzen gelten für mitgelieferte oder nachgeladene Teile: llama.cpp (MIT), Schrift Inter (OFL 1.1), Modell Qwen3.5-4B (Apache 2.0, wird beim ersten Start geladen).
