# Contributing to LogSight

Two things are worth contributing: **translations** (the common case) and code. Both have a test
that decides whether a change is acceptable, so neither needs a discussion first.

## Translations

The UI catalogue lives in [`locales/`](locales): one YAML file per language, flat dotted keys.

```yaml
_version: 1
ui.open: "Open"
ui.open.log_files: "Log files"
status.matches: "{count} matches in {ms} ms"
```

`en.yml` is the source of truth. `zh-CN.yml` is the only translation shipped today.

### Adding a language

1. **Copy the English file.**

   ```sh
   cp locales/en.yml locales/de.yml
   ```

   The file name is the language tag the app resolves against (BCP 47: `de`, `pt-BR`, `zh-TW`).
   Keep the `_version: 1` line and every key; translate only the values. Keys are also the lookup
   ids — renaming one breaks the UI silently, so never touch the left-hand side.

2. **Translate the values.** Rules that the tests enforce:

   - every `{name}` placeholder in the English value must appear in yours, spelled identically
     (`{count}`, `{path}`, `{error}` …). Position and order are free, and you may repeat one.
   - never build a sentence by concatenation and never add a placeholder that is not in the
     English value.
   - log content is not translated; nor are log level tokens (`ERROR`, `WARN`, …), the encoding
     names (`UTF-8`, `GBK`, …) or `LogSight` itself.
   - keep the leading/trailing spacing of values that are glued to other text, e.g.
     `"  … (+{bytes} bytes not shown)"` starts with two spaces on purpose.
   - untranslated keys are fine to leave out **only** in a runtime file (see step 5); a file that
     ships embedded must be complete.

3. **Run the contract tests.**

   ```sh
   cargo test -j 4 --test i18n
   ```

   It fails with a list of offending keys if:

   - `en` and your file disagree on the key set (missing *or* extra),
   - a `{placeholder}` set differs for the same key,
   - a value is empty,
   - a key does not resolve in your locale (i.e. it fell through to the key itself).

4. **Look at it.** `cargo run --release -- --lang de path/to/some.log`, or in the app: the
   **language** dropdown in the top bar. Switching is instant; no restart.

   For catching *missing* strings, run with the pseudo-locale:

   ```sh
   cargo run --release -- --lang en-XA path/to/some.log
   ```

   Every translated label becomes `[!!key!!]`. Anything that still reads like English is a
   hardcoded string — please open an issue (or a PR adding the key to both files).

5. **Ship it either way.** A rebuilt binary embeds `locales/*.yml`. Without a rebuild, drop the
   file into a `locales/` folder next to `logsight.exe`; it overrides the embedded strings per key
   and anything you omit falls back to English.

### Adding a string to the UI

1. Add the key to **both** `locales/en.yml` and `locales/zh-CN.yml`.
2. Use it in code — never a literal in a widget call:

   ```rust
   ui.label(i18n::tr("ui.follow"));
   ui.label(i18n::tr_args("status.matches", &[("count", &n.to_string()), ("ms", "12")]));
   ```

   `tr` / `tr_args` live in `src/i18n.rs`; the crate is `logsight::i18n`.
3. `cargo test -j 4 --test i18n` (key sets) and `cargo test -j 4 --lib` (lookup behaviour).

## Code

```sh
cargo build --release -j 4     # add -j 4 on a small machine; keeps the fan-out bounded
cargo test -j 4                # must be green, and run alone: do not build and test at once
```

- Keep the streaming paths streaming: the index, search and render loops must stay O(visible rows)
  in memory. `tests/index.rs` has the block-alignment guard — if you touch `file.rs`, keep it.
- Anything that decodes bytes must go through `Encoding::decode`, which never panics and never
  drops a line (`U+FFFD` instead). New encodings belong in `Encoding` and in
  `tests/encoding_fixtures.rs`.
- New UI text must be translated (see above). `cargo test --test i18n` is the gate.
- Benchmark discipline: numbers in the README come from `scripts/gen_log.py` + `--bench` on a 1 GB
  file, with the raw output in `docs/bench.txt`. Do not lower a number you have not re-measured.

## Reporting a bug

Include the file size, the encoding shown in the status bar (and whether it says *auto-detected* or
*manual*), and whether forcing the encoding fixes it. That triple separates "detection" bugs from
"decoding" bugs from "rendering" bugs.
