# Noctado

*Damit es nicht wieder spät wird.*

Mac-App, die im Hintergrund Mails liest und daraus To-dos vorschlägt. Das Sprachmodell läuft lokal, Inhalte verlassen den Mac nicht.

## Entwickeln

Braucht Rust, Node, pnpm, Xcode 26 oder neuer und einen Mac mit Apple Silicon.

```sh
pnpm install
scripts/fetch-llama.sh        # llama.cpp, einmalig
pnpm tauri dev                # NOCTADO_DATA_DIR=/pfad trennt Testdaten ab
pnpm tauri build --ci         # .dmg in src-tauri/target/release/bundle/dmg
```

**Update auf dem eigenen Mac:** `pnpm update-app` baut Noctado, beendet die laufende App, ersetzt sie in „Programme“ und startet sie neu. Daten und Modell bleiben. Signiert mit dem eigenen „Apple Development“-Zertifikat, damit macOS Erlaubnisse behält. Gesperrte Zertifikate überspringt das Skript, sonst stuft macOS die App als Schadsoftware ein. Diese Version enthält die Apple-ID-Adresse, also nicht weitergeben.

Das `.dmg` aus `pnpm tauri build` ist nur ad hoc signiert und läuft auf dem Mac, auf dem es gebaut wurde. Für andere: nächster Abschnitt.

Tests: `pnpm test` und `cargo test` in `src-tauri`.

**Hieß bis Dezember 2026 Nox:** Beim ersten Start übernimmt Noctado To-dos, Einstellungen, Modell und Anmeldungen (`src-tauri/src/legacy.rs`). macOS fragt neu nach Erlaubnissen, „Bei Anmeldung starten“ neu einschalten. Die alten Daten bleiben in `~/Library/Application Support/com.nox.desktop`, bis du den Ordner löschst.

## Weitergeben

`pnpm release` baut ein Noctado, das sich auf fremden Macs ohne Warnung öffnen lässt und sich selbst aktualisiert. Es lädt nichts hoch, sondern nennt am Ende den Befehl dafür. Fehlt etwas, listet es das auf. Läuft ab macOS 13.3 auf Apple Silicon.

Einmalig:

1. **Zertifikat:** „Developer ID Application“, braucht eine bezahlte Mitgliedschaft im Apple Developer Program ([Anleitung](https://v2.tauri.app/distribute/sign/macos/)).
2. **Notarisierung:** API-Schlüssel in App Store Connect anlegen, dann `APPLE_API_ISSUER`, `APPLE_API_KEY` (Schlüssel-ID) und `APPLE_API_KEY_PATH` (`.p8`-Datei) setzen.
3. **Update-Schlüssel:** `pnpm tauri signer generate -w ~/.tauri/noctado.key`, den Inhalt von `noctado.key.pub` als `pubkey` in `src-tauri/tauri.release.conf.json` eintragen. Hat der Schlüssel ein Passwort, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` setzen. **Den privaten Schlüssel sichern:** Ohne ihn bekommt keine verteilte App je wieder ein Update.
4. **Update-Adresse:** als `endpoints` in derselben Datei, bei GitHub `https://github.com/NAME/noctado/releases/latest/download/latest.json`. Muss ohne Anmeldung erreichbar sein, das Repo also öffentlich. Steht fest in jeder verteilten App.

Je Release: `version` in `src-tauri/Cargo.toml` erhöhen (einzige Stelle), committen, `pnpm release`.

`pnpm release --trial` baut dasselbe mit dem eigenen Entwicklerzertifikat und ohne Notarisierung, nur zum Prüfen.

**Updates:** Noctado fragt beim Start und alle sechs Stunden nach und installiert erst auf Klick (`src-tauri/src/update.rs`). Übertragen wird nur die Anfrage selbst, keine Inhalte. Selbst gebaute Versionen (`pnpm update-app`) fragen nie.

## Einführung

Beim ersten Start erklären drei kurze Schritte (`src/Welcome.tsx`), was Noctado tut, laden das Modell und verbinden Apple Mail. Danach zeigt ein zunehmender Mond (`src/Moon.tsx`) den echten Fortschritt von Download und erstem Lesen. Erneut ansehen: Einstellungen → „Einführung ansehen“.

## Eigene To-dos

`N` tippen, `S` sprechen, `↵` sichern, `Esc` verwerfen. Das To-do steht sofort in der Liste, das Modell ergänzt danach das Datum. Gesprochenes wird zusätzlich geglättet und bei mehreren Aufgaben getrennt, Getipptes bleibt wörtlich.

Sprache wird mit dem Modell erkannt, das macOS ab Version 26 mitbringt (`src-tauri/speech/main.swift`, gebaut von `build.rs`). Auf älteren Systemen fehlt der Knopf. Audio wird nicht gespeichert. Test ohne Mikrofon: `src-tauri/binaries/speech/noctado-speech file aufnahme.wav`.

## Details

`Esc` oder × schließt die Details rechts, die Liste nutzt dann die ganze Breite. Alle Tasten gelten weiter für das markierte To-do. Leertaste oder ein Klick auf ein To-do öffnet sie wieder.

Erledigtes steht eingeklappt ganz unten in der Liste. Verworfenes und die Suche: `⌘F`.

## Datum, Wiederholung, Erinnerung

`D` setzt Datum, Uhrzeit, Wiederholung und Vorab-Erinnerung. Ein Klick in den Text rechts ändert ihn (`↵` sichert, `Esc` verwirft). Was du änderst, überschreibt das Modell nicht mehr.

- **Wiederholung:** täglich, werktags, wöchentlich, monatlich, jährlich, immer im festen Rhythmus. „Erledigt“ legt den nächsten Termin an, `Z` nimmt ihn zurück. Verpasste Termine werden übersprungen. Beenden: Wiederholen auf „nie“.
- **Erkennung:** auch aus Notizen, Mails und Chats („jeden Montag“). Das Modell findet die Stelle, `src-tauri/src/repeat.rs` liest den Rhythmus aus den echten Worten. Andere Rhythmen, z. B. alle zwei Wochen, werden nicht übernommen.
- **Erinnerung:** nur für angenommene To-dos, zur Uhrzeit oder zur üblichen Zeit aus den Einstellungen (9:00), auf Wunsch zusätzlich vorab. Klick öffnet das To-do. Noctado muss laufen, das Fenster darf zu sein. Verpasstes kommt nach Ruhezustand oder Neustart nach.
- Kommt nichts an: Einstellungen → „Test senden“, dann Systemeinstellungen → Mitteilungen → Noctado. Bei `pnpm tauri dev` laufen Mitteilungen unter „Terminal“.

## Liste nach Tagen

Überfällig, Heute, Morgen, Diese Woche, Nächste Woche, Später, Ohne Datum. Wochen beginnen am Montag. `M` verschiebt auf morgen, `W` auf nächsten Montag, bei Regelmäßigem nur diesen einen Termin.

## Erledigtes erkennen

Noctado liest auch, was du selbst schreibst: gesendete Mails und eigene Zeilen in Teams.

- **Scheint erledigt:** Sagt eine spätere Nachricht im selben Verlauf, dass ein To-do erledigt ist, wandert es nach unten zu „Erledigt“, mit Zitat und bis zur Bestätigung als „zu bestätigen“ gezählt. `↵` erledigt, `X` lässt es offen. Von selbst hakt Noctado nie etwas ab. Im Zweifel fragt es nicht (`src-tauri/src/settle.rs`).
- **Zusagen:** „Ich schicke dir das bis Freitag“ wird als To-do vorgeschlagen.
- **Warte auf:** „Kannst du mir den Vertrag schicken?“ wird vorgeschlagen und landet unten in der Liste. Ohne Frist erinnert Noctado nach drei Werktagen ans Nachfragen (`src-tauri/src/outgoing.rs`).
- Verglichen wird nur innerhalb eines Verlaufs. Wer auf einem anderen Weg antwortet, hakt selbst ab.

## Suchen, Erledigtes, Gelesenes

`⌘F` oder die Uhr oben rechts. „Erledigt“ holt To-dos zurück und durchsucht alle. „Gelesen“ zeigt, was Noctado aus jeder Nachricht gemacht hat, macht aus Übersehenem ein To-do und liest Fehlgeschlagenes erneut. Oben steht, wie oft die Vorschläge der letzten 30 Tage richtig waren.

## Keine doppelten To-dos

- Dieselbe Mail aus zwei Quellen (Apple Mail und Outlook) zählt einmal, erkannt an ihrer Message-ID.
- Jedes neue To-do vergleicht das Modell mit der Liste (`src-tauri/src/same.rs`). Ist es dieselbe Aufgabe, hängt es rechts unter dem vorhandenen, „Als eigenes To-do“ trennt es wieder.
- Im Zweifel bleibt es doppelt, damit nichts verloren geht. Zwei verschiedene Daten sind immer zwei To-dos. Erledigtes und Verworfenes wird nur im selben Mail-Verlauf verglichen.

## Apple Mail

Standardweg, ohne Registrierung: Noctado fragt das laufende Mail-Programm per AppleScript nach den Posteingängen und Gesendet-Ordnern aller Konten, beim ersten Mal die letzten 24 Stunden. macOS fragt einmal um Erlaubnis, nach jedem neuen ad hoc signierten Build erneut. Ist Mail geschlossen, wartet Noctado.

`cargo test --lib real_mail -- --ignored --nocapture` prüft den Abruf am echten Postfach und gibt nur Zahlen aus.

## Teams

Einzel-, Gruppen- und Besprechungschats, keine Kanäle. Beim ersten Mal die letzten 24 Stunden, danach alle zwei Minuten Neues. Neue Zeilen eines Chats liest das Modell zusammen, die letzten sechs davor als Zusammenhang. Aus eigenen Zeilen werden nur Zusagen und „Warte auf“.

Braucht eine Anwendungs-ID (nächster Abschnitt) mit `Chat.Read`. Nur Firmenkonten, private Microsoft-Konten unterstützt die Schnittstelle nicht.

## Anwendungs-ID für Teams und Outlook

Eine ID reicht für beide, die Anmeldung ist getrennt: Teams bekommt nie Zugriff auf Mails und umgekehrt. Einmal pro Organisation im [Entra Admin Center](https://entra.microsoft.com) unter App-Registrierungen:

1. **Neue Registrierung**, Unterstützte Kontotypen **Mehrere Entra ID-Mandanten**. Bei „Nur einzelner Mandant“ schlägt die Anmeldung fehl.
2. Verwalten → **Authentifizierung** → Umleitungs-URI hinzufügen → Plattform für Mobil- und Desktopanwendungen (nicht „Web“), eigene URI `http://localhost`. Kein Geheimnis anlegen.
3. Verwalten → **API-Berechtigungen**, Microsoft Graph, delegiert: `User.Read`, `offline_access`, dazu `Chat.Read` für Teams und `Mail.Read` für Outlook. Nach Microsofts Standardrichtlinie muss ein Admin beides freigeben: **Administratorzustimmung erteilen**.
4. Übersicht → **Anwendungs-ID (Client-ID)** kopieren und in Noctado eintragen. Nicht die Verzeichnis-ID.

## Modell messen

```sh
cd src-tauri
cargo run --example eval -- binaries/llama/llama-server <modell.gguf> ../eval/synthetic.jsonl
```

Chats: dasselbe mit `../eval/chats-4.jsonl`.

Erkennung doppelter To-dos: `cargo run --example duplicates -- binaries/llama/llama-server <modell.gguf> ../eval/duplicates-6.json`

Erledigtes, Zusagen und „Warte auf“: `cargo run --example replies -- binaries/llama/llama-server <modell.gguf> ../eval/settle-4.jsonl`, ebenso `outgoing-3.jsonl`.

Eigene Entscheidungen als Testfälle, nur lokal: `cargo run --example export -- ~/Library/Application\ Support/com.noctado.desktop/noctado.db ../eval/real.jsonl`, danach `eval` damit starten. Die Datei enthält echte Nachrichten. Nachrichten ohne To-do gelten als richtig erkannt.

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
- `src-tauri/src/update.rs`: sucht und installiert neue Versionen
- `src/`: Oberfläche, ohne Zugriff auf Netz oder Tokens

## Lizenz

[MIT](LICENSE). Andere Lizenzen gelten für mitgelieferte oder nachgeladene Teile: llama.cpp (MIT), Schrift Inter (OFL 1.1), Modell Qwen3.5-4B (Apache 2.0, wird beim ersten Start geladen).
