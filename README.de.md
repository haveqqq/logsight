<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  Ein schneller, schreibgeschützter Betrachter für Logdateien ab 1 GB — Rust + egui, ein einziges Programm.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.en.md">English</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a> | Deutsch
</p>

> Community-Übersetzung: Dieses Dokument wurde vom Projektautor übersetzt. Korrekturen von Muttersprachlern sind willkommen.

Es übernimmt nur die Hälfte „große Datei + Log-Färbung“ von Werkzeugen wie EmEditor — es ist ein Betrachter, kein Editor.

- **Öffnen per mmap** — die Datei wird nie in den Speicher gelesen; erstes Bild nach ca. 0,3–0,5 s
- **Sparse-Zeilenindex** wird im Hintergrund aufgebaut, Scrollen ist schon währenddessen möglich
- nur sichtbare Zeilen werden dekodiert, eingefärbt und gesetzt (Galley-Cache, kein Neu-Setzen)
- Level-Filter mit Zählern, Literal-/Regex-Suche, „nur Treffer“, Tail-Verfolgung
- integrierte Hervorhebung für syslog / logback / Python / JSONL, eigene Regeln per `logsight.toml`
- ein einziges Programm, keine Laufzeitabhängigkeiten
- **UI auf Englisch / Chinesisch (vereinfacht und traditionell) / Deutsch** — sofortiger Wechsel, standardmäßig Systemsprache, Community-Übersetzungen aus `locales/` neben der EXE (kein Neubauen)
- **Noto Sans Mono CJK SC enthalten** (OFL 1.1): Latein, Kyrillisch, Chinesisch, Japanisch und Koreanisch erscheinen ohne Tofu und bleiben spaltengenau
- Kodierungserkennung mit manueller Auswahl: UTF-8, UTF-16LE/BE, GBK, Big5, Shift_JIS, Windows-1252; ungültige Bytes werden zu `U+FFFD`, keine Zeile geht verloren
- **horizontales Scrollen + rechte Seitenleiste** — Zeilen werden nie umbrochen, die Zeilennummern bleiben stehen; Shift+Mausrad, `←/→` und `Home/End` scrollen seitwärts, lange Zeilen werden erst bei 32 KiB gekürzt; ein Klick auf eine Zeile zeigt den **Volltext** in der rechten Seitenleiste (markierbar, kopierbar, `Esc` schließt)
- **Dichtekarte** in dieser Seitenleiste — der ganzen Datei als ein senkrechter Streifen, eingefärbt danach, wo sich ERROR/WARN/INFO häufen; Klick oder Ziehen springt dorthin, der sichtbare Bereich ist umrahmt, und die Stufenzahlen darunter filtern genau wie die Kopfzeile (`Ctrl+]` schaltet die Seitenleiste, an der Kante ziehen ändert die Breite)
- **Suchnavigation und Zeilensprung** — bei Suchtreffern springen `F3` / `Shift+F3` mit Umlauf durch die Trefferzeilen (Statusleiste zeigt Treffer k / N, Ansicht scrollt zur Zeile und Trefferspalte); `Ctrl+G` oder Klick auf die Zeilennummer in der Statusleiste öffnet ein Sprungfeld (`Enter` springt, `Esc` bricht ab)

## Screenshots

Echte Screenshots des Release-Builds auf einem Demo-Log (INFO/WARN/ERROR/DEBUG, JSONL und eine 6-KB-Zeile):

| Hauptfenster | Zeilendetail |
|---|---|
| ![Englisches Hauptfenster](docs/screenshots/main-en.png) | ![Zeilendetail](docs/screenshots/detail-en.png) |
| Level-Farben, Filterleiste, rechte Seitenleiste mit der Dichtekarte | Eine angeklickte 6-KB-Zeile mit Volltext im Detail-Tab der Seitenleiste |

Chinesische Oberfläche, der „N neue Zeilen“-Knopf beim pausierten Folgen und eine JSONL-Zeile mit ihren Feldern:
[main-zh.png](docs/screenshots/main-zh.png), [follow-zh.png](docs/screenshots/follow-zh.png),
[detail-json-zh.png](docs/screenshots/detail-json-zh.png).

## Bauen

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

Artefakt: `target/release/logsight.exe` (ca. 24 MB, davon ca. 15,1 MB eingebettete CJK-Schrift).
Benötigt Rust 1.95+ (Edition 2021). Windows ist das Hauptziel; außer der RSS-Abfrage gibt es keine Windows-spezifische Logik.

## Starten

```sh
logsight big.log                       # Betrachter öffnen
logsight --toml rules.toml big.log     # zusätzliche Hervorhebungsregeln
logsight --lang de big.log             # UI-Sprache erzwingen (auto | en | zh-CN | en-XA)
logsight --follow app.log              # im Tail-Modus starten
logsight --bench big.log               # Headless-Benchmark (Index/Suche/Speicher)
logsight --bench-window big.log        # echten Kaltstart messen und beenden
logsight --bench-scroll big.log        # 10.000 Zeilen scrollen, Frame-Zeiten ausgeben
```

Dateien lassen sich auch ins Fenster ziehen oder über **Öffnen** laden.

`logsight.toml` wird neben der EXE und dann im aktuellen Verzeichnis gesucht (`--toml` überschreibt).

## UI-Sprachen

| | |
|---|---|
| enthalten | Englisch (`en`), Chinesisch vereinfacht (`zh-CN`), traditionell (`zh-TW`), Japanisch (`ja`), Koreanisch (`ko`), Deutsch (`de`) |
| Einstellung | `language` in `logsight.toml`, `--lang` oder die Sprachauswahl in der Kopfzeile (sofort wirksam) |
| `auto` | folgt der Systemsprache (`sys-locale`), sonst `en` |
| weitere | `de.yml` (oder `.yaml`/`.json`/`.toml`) in `locales/` neben der EXE; überschreibt Schlüssel einzeln, fehlende fallen auf Englisch zurück |

Log-Inhalte werden nie übersetzt — nur die Oberfläche.

Nicht übersetzte Strings finden: mit `--lang en-XA` starten; alle übersetzten Labels werden zu `[!!key!!]`, verbleibendes Englisch ist hartkodiert.

## Oberfläche

| Bereich | Inhalt |
|---------|--------|
| Kopfzeile | Öffnen · Dateiname + Größe · Suchfeld · `Aa` · `.*` · nur Treffer · Folgen · Regeln neu laden · Seitenleiste · **Sprache** · **Kodierung** |
| Filterleiste | `alle` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER`-Chips mit Zeilenzahlen |
| Hauptbereich | Zeilennummern (bleiben beim seitlichen Scrollen stehen) + virtuelles Scrollen, Level-Farben, Zeitstempel, JSON-Schlüssel/Strings/Zahlen, ERROR-Zeilen mit rotem Hintergrund, horizontaler Scrollbalken unten |
| Seitenleiste · Karte | senkrechter Dichtestreifen der ganzen Datei (ERROR/WARN/INFO-Farben), Klick oder Ziehen springt zur Zeile, der sichtbare Bereich ist umrahmt; die Stufenzahlen darunter schalten denselben Filter wie die Kopfzeile; unter 900 px Fensterbreite startet die Seitenleiste eingeklappt, Zustand, Tab und Breite werden gemerkt |
| Seitenleiste · Detail | Klick auf eine Zeile zeigt den Volltext (umgebrochen, markierbar, kopierbar) sowie `Kopieren` / `Schließen`; eine gültige JSON-Zeile listet zusätzlich ihre Felder (`key / value`, verschachtelte Werte als kompaktes JSON, jedes Feld vollständig kopierbar); `Esc` schließt, erneuter Klick auf dieselbe Zeile schaltet um |
| Zeilensprung-Feld | `Ctrl+G` oder Klick auf die Zeilennummer in der Statusleiste; Zeile in 1..=Gesamtzahl eingeben, `Enter` springt hin und wählt sie aus, `Esc` bricht ab; Werte über dem Dateiende werden auf die letzte Zeile geklemmt, 0, negative und nicht-numerische Eingaben lassen das Feld mit einem Hinweis offen |
| Statusleiste | aktuelle Zeile (Klick springt zu einer Zeile) / sichtbare Zeilen · Kodierung (automatisch/manuell) · Indexfortschritt oder -dauer · Trefferzahl + aktueller Treffer k / N + Suchdauer · Working Set / privater Speicher |

Tastenkürzel: `Ctrl+O` öffnen · `Ctrl+F` Suche · `F3` nächster Treffer · `Shift+F3` vorheriger Treffer · `Ctrl+G` zu Zeile springen · `Ctrl+R` Regeln neu laden · `Ctrl+]` rechte Seitenleiste · `Esc` Detail schließen / Suche leeren.
`↑/↓` und `PageUp/PageDown` scrollen vertikal, `←/→`, `Home/End` und `Shift+Mausrad` horizontal (die Zeilennummern bleiben stehen).

Gibt es Suchtreffer, springen `F3` / `Shift+F3` mit Umlauf vorwärts / rückwärts durch die Trefferzeilen, wählen die Zeile aus, scrollen sie in den sichtbaren Bereich und seitlich zur Trefferspalte (Statusleiste: `Treffer k / N`). Ändern der Suchbedingung oder Kürzen/Rotation der Datei setzt die Trefferposition zurück; `F3` ohne Suchbegriff, ohne Treffer oder während des Scannens zeigt nur einen Hinweis. `Ctrl+G` (oder Klick auf die Zeilennummer in der Statusleiste) öffnet das Sprungfeld: Zeilennummern zählen ab 1, `Enter` springt hin und wählt die Zeile aus; Werte über dem Dateiende werden auf die letzte Zeile geklemmt, 0, negative und nicht-numerische Eingaben lassen das Feld mit einem Hinweis offen; `Esc` schließt nur das Feld.

## Konfiguration

```toml
# logsight.toml — Einstellungen und Regeln in einer Datei
language = "auto"        # auto | en | de | zh-CN | zh-TW | beliebige Sprache in locales/

[[rules]]
name = "level"
pattern = '\b(ERROR|FATAL)\b'
color = "#ff6b81"
bold = true

[[rules]]
name = "tenant"
pattern = '\btenant=[a-z0-9-]+'
color = "#7fd1ff"
italic = true
enabled = false
```

Schlüssel: `name`, `pattern` (Regex), `color`, `bold`, `italic`, `background`, `enabled`.
Kaputtes TOML, ungültige Farben oder Regexe erscheinen rot in der Filterleiste; die eingebauten Regeln laufen weiter.

## Aufbau

### Öffnen und Index (`src/file.rs`)

Die ganze Datei wird per `mmap` eingebunden; ein dauerhafter Index-Thread scannt mit `memchr` und hängt an den Index an.

- **Indexgranularität: ein `u64` pro 64 Zeilen**. Zeile *n* liest `starts[n/64]` und läuft höchstens 63 Zeilenumbrüche weiter; 1 GB / 6,5 Mio. Zeilen belegen **0,78 MB** statt 52 MB.
- Der Indexer veröffentlicht alle 1 MiB `starts`/`total_lines`/Level-Zähler unter einem Mutex, sodass bereits indizierte Bereiche scrollbar sind.
- Derselbe Durchlauf klassifiziert das Level aus den ersten 160 Bytes und summiert die Zähler für die Chips.
- **Wachstum**: `set_data` richtet den Thread auf ein neues Mapping; die unvollendete letzte Zeile wird zurückgerollt, damit keine doppelten Zeilennummern entstehen. **Kürzen/Rotation** setzt den Index zurück.
- Kodierung wird einmal aus 64 KiB bestimmt: **BOM** → **NUL-Dichte UTF-16** → **UTF-8-Prüfung** (wenige defekte Bytes toleriert) → **`chardetng`** → **UTF-8 lossy**. Dekodiert wird pro sichtbarer Zeile (`Cow<str>`).
- Die **Kodierungsauswahl** überschreibt die Schätzung; Neu-Dekodieren ist billig, da der Index Byte-Offsets speichert. Nur bei anderer Zeilenumbruchbreite (UTF-16 ↔ Rest) wird neu indexiert.

### Rendering (`src/render.rs`, `src/main.rs`)

`ScrollArea::show_rows` liefert nur den sichtbaren Bereich. Jede Zeile wird aus dem mmap geschnitten, dekodiert, hervorgehoben und als ein `LayoutJob` gezeichnet.

- Galleys liegen in einem 512-Zeilen-FIFO, Schlüssel `(cache epoch, line)`; Regeln/Datei/Ergebnis ändern die Epoche.
- Zeilen über **32 KiB** werden mit `… (+N bytes not shown)` gekürzt, damit eine pathologische Zeile kein Frame blockiert;
  das Detail-Panel zeigt die ganze Zeile.
- Die Zeilennummern werden getrennt vom Text gezeichnet: die Text-Galley sitzt bei `x - h_offset`, die Nummern bleiben
  stehen, horizontales Scrollen nimmt sie also nicht mit. Die Inhaltsbreite kommt aus der Byte-Länge der längsten Zeile,
  die der Index mitschreibt (`max_line_len`) — nicht aus dem Messen jeder Zeile.
- Feste Zeilenhöhe (Schriftzeilenhöhe + 3) ermöglicht exaktes virtuelles Scrollen.

### Suche (`src/search.rs`)

Ein abbrechbarer Thread pro Anfrage:

- Zeilenlauf per `memchr` (keine Allokation pro Zeile)
- Literal, Groß-/Kleinschreibung beachtend: `memchr::memmem` (SIMD)
- Literal, ignoriert: `memchr2` + `eq_ignore_ascii_case`
- Regex: `regex::bytes` mit `case_insensitive`, damit ungültiges UTF-8 (GBK) nicht abbricht
- Fortschritt und Abbruchprüfung alle 1 MiB
- Derselbe Lauf baut die Liste für die Level-Chips, sodass „nur Treffer“ + Level-Filter ein Scan sind

Tail-Folgen nutzt `notify`; bei Änderung wird neu gemappt und ab dem letzten Offset weiterindiziert. Suchen werden bei Anhängen **nicht** automatisch wiederholt (Status: „Datei gewachsen — Ergebnis veraltet“).

### Internationalisierung (`src/i18n.rs`, `locales/`)

`rust-i18n` bettet `locales/*.yml` zur Compile-Zeit ein (`i18n!("locales")`, `fallback = "en"`). Beim Start wird ein `locales/`-Ordner neben der EXE darüber geladen.

- Alle UI-Strings laufen über `i18n::tr("key")` / `tr_args`; Schlüssel sind die IDs.
- Platzhalter sind benannt (`{count}`, `{path}`), es gibt keine String-Verkettung.
- Reihenfolge: Laufzeit-Override aktive Sprache → Laufzeit-`en` → eingebettete Sprache → eingebettetes `en`.
- Sprachauflösung: Einstellung → `sys-locale` → `en` (`zh-Hant-TW` → `zh-TW`).
- `--lang en-XA` ist eine Pseudo-Sprache: jeder String wird `[!!key!!]` und zeigt Hartkodiertes.

### Schriften (`src/fonts.rs`, `assets/fonts/`)

Zwei Schriften, beide beim Start bestimmt:

- **Logtext** — Noto Sans Mono CJK SC **Medium** (OFL 1.1, `assets/fonts/LICENSE`), per
  `include_bytes!` eingebettet und als erste Schrift der Monospace-Familie registriert. Die
  Vorschubbreite eines halbbreiten Zeichens ist exakt halb so groß wie die eines vollbreiten
  CJK-Zeichens, Spalten bleiben also auch bei gemischten Schriftsystemen ausgerichtet. Upstream
  liefert diese Familie nur als Regular und Bold, deshalb ist die beiliegende Datei die
  `wght=500`-Instanz der Variablenschrift: eine Stufe kräftiger als Regular, gleiche Outlines und
  Metriken.
- **UI-Text** — die proportionale CJK-Sans des Systems. Windows versucht Microsoft YaHei
  (`C:\Windows\Fonts\msyh.ttc`, Face 0), dann `msyhl.ttc`, dann `simhei.ttf`; macOS PingFang, dann
  STHeiti; Linux `NotoSansCJK-Regular.ttc` unter `/usr/share/fonts/...`. Gelesen wird beim Start
  inklusive Sammlungsindex, `.ttc` funktioniert also. **Es wird keine Systemschrift installiert und
  keine mitgeliefert**: ist keiner der Pfade lesbar, fällt die UI auf die eingebettete
  Monospace-Schrift zurück und rendert weiter. Der Code prüft nur Pfade und schreibt nie.
- Hinter beiden Familien bleiben egui-Schriften als Fallback (Symbole, Emoji, alles, was die
  beiden Schriften nicht abdecken).

Die Schrift ist einen Punkt größer als egui-Standard (Fließtext 13 → 14, klein 9 → 10, Überschrift
18 → 19); Logzeilen nutzen 14 pt, ihre Höhe kommt aus den Metriken der Schrift und nie aus einer
Konstante.

Kosten: die eingebettete Schrift sind ca. 15,1 MB der EXE — der kräftigere Schnitt ändert das
nicht. Die Systemschrift kostet kein Byte im Binary; der Preis ist eine Monospace-UI auf Rechnern
ohne System-CJK-Sans.

## Leistung

Entwicklungsrechner: **i7-13700, 64 GB RAM, Windows, NVMe**. Datei: 1.073.741.824 Bytes, **6.520.152 Zeilen**.

| Metrik | Ziel | Gemessen (Median) | Ergebnis |
|---|---|---|---|
| Kaltstart → erstes interaktives Bild | < 1,5 s | **0,115 s** | bestanden |
| Vollständiger Index von 1 GB | < 6 s | **0,44 s** | bestanden |
| Literalsuche 1 GB (`ERROR`) | < 3 s | **0,64 s** (990.028 Treffer) | bestanden |
| Regexsuche 1 GB | Fortschritt + abbrechbar | **0,28 s** (1.392.360 Treffer) | bestanden |
| Spitzenspeicher | < 400 MB | **49 MB privater Commit** (Working Set enthält mmap) | siehe Hinweis |
| 10.000 Zeilen scrollen | kein sichtbares Stocken | p50 **6,98 ms**, p95 **7,3 ms**, max. **13,9 ms** | bestanden |
| Release-Programm | ≤ 30 MB | **23,6 MB** (24 758 784 Bytes, davon 15,1 MB Schrift) | bestanden |

Speicherhinweis: Das Working Set enthält alle berührten mmap-Seiten, daher zeigt eine 1-GB-Datei ca. 1.063 MB „RSS“ — das ist rückgewinnbarer Page-Cache. Der Wert für „< 400 MB“ ist der private Commit: **ca. 50 MB**.

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

## Tests

`cargo test` prüft Index (CRLF, letzte Zeile, leere Datei, sehr lange Zeile, 64-Zeilen-Grenzen), Kodierungen (UTF-8/UTF-16/GBK/Big5/Shift_JIS/Windows-1252, ungültige Bytes, an Zeilengrenze geteilte Zeichen), i18n (Schlüssel-/Platzhaltergleichheit, Pseudo-Sprache, Fallback), Suche (Literal/Regex/Groß-Klein/Abbruch/Fortschritt), Level-Klassifikation, horizontales Scrollen (Inhaltsbreite, Shift+Mausrad nur horizontal,
normales Mausrad nur vertikal), Zeilendetail (öffnen/schließen/umschalten, Volltext einer sehr langen Zeile,
ungültige Bytes → `U+FFFD`), längste Zeile sowie Breitenschätzung und Offset-Clamp und Schrift-Glyphen.

## Sprache hinzufügen

1. `locales/en.yml` nach `locales/<tag>.yml` kopieren (BCP 47: `de`, `pt-BR`, `zh-TW` …). `_version: 1` und Schlüssel bleiben, nur Werte übersetzen.
2. Alle `{placeholder}` aus dem Englischen beibehalten (gleicher Name, beliebige Position).
3. In `locales/` neu bauen oder neben die EXE legen und in der Kopfzeile wählen.
4. `cargo test --test i18n` ausführen. Details in [CONTRIBUTING.md](CONTRIBUTING.md).

## Bekannte Einschränkungen

- **Die horizontale Scroll-Breite ist geschätzt.** Beim Indizieren wird die Byte-Länge der längsten Zeile gespeichert (`max_line_len`)
  und in der Monospace-Schrift als ein Zeichen pro Byte geschätzt. CJK wird dadurch überschätzt, was nur etwas Leerraum rechts kostet
  und nie das Zeilenende verdeckt. Mehr als 32 KiB einer Zeile werden nicht gesetzt (Hinweis `+N bytes`); das Detail-Panel ist davon
  nicht betroffen.
- Kein Minimap, kein Bearbeiten, kein Zeilenumbruch.
- Tail-Folgen wiederholt keine aktive Suche (Ergebnis wird als veraltet markiert).
- `bold` wird als hellere Farbe dargestellt (die eingebettete Schrift liegt nur in Medium bei, kein fetter Schnitt).
- Level-Erkennung nur in den ersten 160 Bytes einer Zeile.
- Kodierungserkennung ist heuristisch; eine GBK-Datei mit zufällig gültigem UTF-8 wird als UTF-8 angezeigt.
- Bei UTF-16/GBK/Big5/Shift_JIS sucht die Suche in Rohbytes, die Hervorhebung nutzt dekodiertes UTF-8; CJK-Treffer können zeilenweise gemeldet, aber nicht an der exakten Byteposition markiert werden.
- Eingebettet ist nur Noto Sans Mono CJK SC. Arabisch/Hebräisch haben Glyphen, aber **keine Bidi-Umsortierung**; Thai/Devanagari können fehlen.
- Etwa zwei Drittel der EXE sind die eingebettete CJK-Schrift.
- Die mmap-Datei zählt zum Working Set des Prozesses.
- Release-Builds verwenden `panic = "abort"`.
