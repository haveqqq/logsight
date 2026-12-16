<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  1 GB 以上のログのための高速な読み取り専用ビューア — Rust + egui、単一実行ファイル。
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.en.md">English</a> | <a href="README.zh-TW.md">繁體中文</a> | 日本語 | <a href="README.ko.md">한국어</a> | <a href="README.de.md">Deutsch</a>
</p>

> コミュニティ翻訳：本ドキュメントはプロジェクト作者による翻訳です。ネイティブ話者による修正を歓迎します。

EmEditor のような「巨大ファイル + ログ着色」の部分だけを取り出したツールです。エディタではなくビューアです。

- **mmap でオープン** — ファイルをメモリに読み込まず、最初のフレームは約 0.3–0.5 秒
- **疎な行インデックス** をバックグラウンドで構築し、構築中でもスクロール可能
- 表示中の行だけをデコード・着色・レイアウト（galley キャッシュで再整形なし）
- レベルフィルタ（件数付き）、リテラル/正規表現検索、「一致行のみ」、tail 追従
- syslog / logback / Python / JSONL のハイライトを内蔵、`logsight.toml` でルール追加
- 単一実行ファイル、ランタイム依存なし
- **英語 / 簡体字中国語 / 繁体字中国語 / 日本語 UI** — 即時切替、既定ではシステム言語に追従、exe 隣の `locales/` からコミュニティ翻訳を読み込み可能（再ビルド不要）
- **Noto Sans Mono CJK SC を同梱**（OFL 1.1）：ラテン、キリル、中国語、日本語、韓国語のログが豆腐にならず、等幅の桁も揃う
- エンコーディング自動判定と手動上書き：UTF-8、UTF-16LE/BE、GBK、Big5、Shift_JIS、Windows-1252。不正バイトは `U+FFFD` に置換し、行を捨てない
- **横スクロール + 右サイドバー** — 行は折り返さず、行番号欄は固定。`Shift+ホイール`、`←/→`、`Home/End` で横スクロール、長い行の表示上限は 32 KiB。行をクリックすると右サイドバーに**全文**（選択・コピー可、`Esc` で閉じる）
- **密度マップ**（そのサイドバー内） — ファイル全体を縦 1 本の帯にし、ERROR/WARN/INFO が溜まっている位置を色で表示。クリックまたはドラッグでその行へ移動し、現在の表示範囲は枠で示されます。下のレベル件数は上部バーと同じフィルタとして働きます（`Ctrl+]` で開閉、端をドラッグで幅変更）
- **検索ナビゲーションと行ジャンプ** — 検索結果があるとき `F3` / `Shift+F3` で一致行を循環移動（ステータスバーに一致 k / N を表示し、一致行と一致列へスクロール）。`Ctrl+G` またはステータスバーの現在行クリックで行ジャンプ入力欄を開き、`Enter` で確定、`Esc` でキャンセル

## スクリーンショット

release ビルドの実画面（デモログ: INFO/WARN/ERROR/DEBUG、JSONL、6 KB の長い行を含む）:

| メイン画面 | 行の詳細 |
|---|---|
| ![英語のメイン画面](docs/screenshots/main-en.png) | ![行の詳細パネル](docs/screenshots/detail-en.png) |
| レベル着色、フィルタバー、右サイドバーの密度マップ | 6 KB の行をクリックし、右サイドバーの詳細タブに全文を表示 |

中国語 UI、追従停止時の「N 件の新しい行」ボタン、JSONL 行のフィールド表示: [main-zh.png](docs/screenshots/main-zh.png)、
[follow-zh.png](docs/screenshots/follow-zh.png)、[detail-json-zh.png](docs/screenshots/detail-json-zh.png)。

## ビルド

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

成果物：`target/release/logsight.exe`（約 24 MB、うち約 15.1 MB は同梱フォント）。
Rust 1.95+（edition 2021）が必要です。Windows が主対象ですが、RSS 取得以外に Windows 専用ロジックはありません。

## 実行

```sh
logsight big.log                       # ビューアを開く
logsight --toml rules.toml big.log     # 追加のハイライトルール
logsight --lang zh-CN big.log          # UI 言語を強制（auto | en | zh-CN | en-XA）
logsight --follow app.log              # tail 追従モードで起動
logsight --bench big.log               # ヘッドレス基準測定（索引/検索/メモリ）
logsight --bench-window big.log        # 実ウィンドウのコールドスタートを測定して終了
logsight --bench-scroll big.log        # 10 000 行スクロールしてフレーム時間を出力
```

ウィンドウへのファイルドロップ、または **Open** でも開けます。

`logsight.toml` は exe と同じ場所、次にカレントディレクトリから読み込まれます（`--toml` で上書き）。

## UI 言語

| | |
|---|---|
| 同梱 | 英語（`en`）、簡体字中国語（`zh-CN`）、繁体字中国語（`zh-TW`）、日本語（`ja`）、韓国語（`ko`）、ドイツ語（`de`） |
| 設定 | `logsight.toml` の `language`、`--lang`、または上部バーの言語ドロップダウン（即時反映） |
| `auto` | OS の UI 言語（`sys-locale`）に追従、なければ `en` |
| 追加言語 | exe 隣の `locales/` に `de.yml` などを置くとキー単位で上書き、未指定は英語にフォールバック |

ログ本文は翻訳しません。翻訳対象は UI のみです。

未抽出の文字列を確認するには `--lang en-XA` で起動します。翻訳済みラベルが `[!!key!!]` になり、
英語のまま表示される箇所がハードコードです。

## UI

| 領域 | 内容 |
|------|------|
| 上部バー | 開く · ファイル名 + サイズ · 検索ボックス · `Aa` · `.*` · 一致行のみ · 追従 · ルール再読込 · サイドバー開閉 · **言語** · **エンコーディング** |
| フィルタバー | `all` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` チップ（件数付き） |
| メイン | 行番号（横スクロールしても固定）+ 仮想スクロール、レベル着色、タイムスタンプ、JSON のキー/文字列/数値、ERROR 行の赤背景、下部に横スクロールバー |
| 右サイドバー · マップ | ファイル全体の縦方向の密度帯（ERROR/WARN/INFO の色）、クリックまたはドラッグで移動、現在の表示範囲を枠で表示。下のレベル件数は上部バーと同じフィルタ。ウィンドウ幅 < 900 px では初期状態で閉じ、開閉・タブ・幅は記憶されます |
| 右サイドバー · 詳細 | 行をクリックすると全文（折り返し・選択・コピー可）と `コピー` / `閉じる`。有効な JSON 行ならフィールド一覧（`key / value`、ネストはコンパクト JSON、各フィールドは完全な値をコピー可）も表示。`Esc` で閉じ、同じ行の再クリックで切り替え |
| 行ジャンプ欄 | `Ctrl+G` またはステータスバーの現在行クリックで開く。1..=総行数を入力し `Enter` で移動・選択、`Esc` でキャンセル。総行数を超える値は末尾行にクランプ、0・負数・非数値は入力を保ったままヒントを表示 |
| ステータスバー | 現在行（クリックで行ジャンプ）/ 可視行 · エンコーディング（自動/手動） · 索引の進捗または時間 · 一致件数 + 現在の一致 k / N + 検索時間 · ワーキングセット / プライベートメモリ |

ショートカット：`Ctrl+O` 開く · `Ctrl+F` 検索 · `F3` 次の一致 · `Shift+F3` 前の一致 · `Ctrl+G` 行へ移動 · `Ctrl+R` ルール再読込 · `Ctrl+]` 右サイドバー開閉 · `Esc` 詳細を閉じる / 検索解除。
`↑/↓`・`PageUp/PageDown` は縦方向、`←/→`・`Home/End`・`Shift+ホイール` は横方向にスクロールします（行番号欄は動きません）。

検索結果があるとき、`F3` / `Shift+F3` で一致行を循環的に前後移動し、一致行を選択して表示内にスクロール、さらに一致列まで横スクロールします（ステータスバーに `一致 k / N`）。検索条件の変更やファイルの切り詰め・ローテーションで一致位置はリセットされます。検索語がない・一致がない・スキャン中に `F3` を押すと通知バーにヒントが出るだけです。`Ctrl+G`（またはステータスバーの現在行クリック）で行ジャンプ欄を開き、1 始まりの行番号を `Enter` で移動・選択します。総行数を超える値は末尾行にクランプされ、0・負数・非数値は入力欄を開いたまま範囲を案内します。`Esc` は入力欄だけを閉じ、検索は消去しません。

## 設定

```toml
# logsight.toml — 設定とハイライトルールを 1 ファイルに
language = "auto"        # auto | en | zh-CN | zh-TW | ja | locales/ の任意の言語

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

対応キー：`name`、`pattern`（正規表現）、`color`、`bold`、`italic`、`background`、`enabled`。
TOML 破損・不正な色・不正な正規表現はフィルタバーに赤字で表示され、内蔵ルールは動作を続けます。

## 設計

### オープンと索引（`src/file.rs`）

ファイル全体を `mmap` し、常駐インデクサスレッドが `memchr` で走査して索引を追加します。

- **索引の粒度：64 行ごとに `u64` 1 個**（`LINES_PER_BLOCK`）。行 *n* は `starts[n/64]` から最大 63 個の改行をたどって解決。
  1 GB / 650 万行で **0.78 MB**（行単位索引なら 52 MB）。
- 1 MiB ごとに `starts` / `total_lines` / レベル件数を同じミューテックスで公開し、索引済み部分はすぐスクロール可能。
- 同じ走査で各行先頭 160 バイトからレベルを判定し、チップの件数を集計。
- **成長**：`set_data` で新しいマッピングに切り替え、未終端の最終行を巻き戻してから末尾を索引。**切り詰め/ローテーション**は索引をリセット。
- エンコーディングは 64 KiB サンプルから 1 回だけ判定：**BOM** → **NUL 密度 UTF-16** → **UTF-8 検証**（少数の壊れたバイトを許容）→ **`chardetng`** → **UTF-8 lossy**。
  デコードは可視行単位（`Cow<str>`）。
- **エンコーディングドロップダウン**で上書き可能。索引はバイトオフセットなので再デコードはほぼ無コスト。改行幅が変わる場合のみ索引を再構築。

### レンダリング（`src/render.rs`、`src/main.rs`）

`ScrollArea::show_rows` が返す可視行だけを、mmap からスライス → デコード → ハイライト → 単一の `LayoutJob` にまとめて描画。

- galley は 512 行 FIFO で `(cache epoch, line)` をキーにキャッシュ。ルール・ファイル・結果が変わると epoch を進める。
- **32 KiB** を超える行は `… (+N bytes not shown)` を付けて切り詰め、1 行でフレームを止めない（詳細パネルは全文）。
- 行番号欄は本文と別に描画します。本文 galley は `x - h_offset` に置き、番号はその場に固定するため、
  横スクロールで番号が流れることはありません。内容幅は索引が記録した最長行のバイト数（`max_line_len`）から推定し、
  全行を測ることはしません。
- 行の高さは固定（フォント行高 + 3）。これが仮想スクロールの正確さを支える。

### 検索（`src/search.rs`）

クエリごとにキャンセル可能なスレッド：

- `memchr` で改行を走査（行ごとのアロケーションなし）
- リテラル（大小区別）：`memchr::memmem`（SIMD）
- リテラル（大小無視）：`memchr2` + `eq_ignore_ascii_case`
- 正規表現：`regex::bytes` + `case_insensitive`（不正 UTF-8 でも停止しない）
- 1 MiB ごとに進捗公開とキャンセル確認
- 同じ走査でレベルチップ用の可視行リストも構築し、「一致行のみ」+ レベルフィルタを 1 回で処理

tail 追従は `notify`。変更イベントで再マップし、前回オフセットから索引を継続。追記時に検索は自動再実行しません（「結果が古い」と表示）。

### 国際化（`src/i18n.rs`、`locales/`）

`rust-i18n` が `locales/*.yml` をコンパイル時に埋め込み（`i18n!("locales")`、`fallback = "en"`）。起動時に exe 隣の `locales/` を上書き読み込みします。

- すべての UI 文字列は `i18n::tr("key")` / `tr_args`。キーが識別子。
- プレースホルダは名前付き（`{count}`、`{path}`）で、文字列連結は一切なし。
- 検索順：実行時上書き（現在ロケール）→ 実行時 `en` → 埋め込みロケール → 埋め込み `en`。
- ロケール解決：設定 → `sys-locale` → `en`（`zh-Hant-TW` は `zh-TW` に一致）。
- `--lang en-XA` は擬似ロケールで、全文字列が `[!!key!!]` になり、ハードコードを発見できます。

### フォント（`src/fonts.rs`、`assets/fonts/`）

起動時に 2 つのフェイスを決めます。

- **ログ文字** — Noto Sans Mono CJK SC **Medium**（OFL 1.1、`assets/fonts/LICENSE`）を
  `include_bytes!` で埋め込み、等幅ファミリの先頭に登録。半角ラテン/キリルの送り幅は全角 CJK の
  ちょうど半分なので、混在行でも桁が揃います。上流は Regular と Bold しか配布していないため、
  同梱ファイルは可変フォントの `wght=500` インスタンスです（Regular より一段太いだけで、
  字形とメトリクスは同じ）。
- **UI 文字** — システムの比例 CJK サンセリフ。Windows は Microsoft YaHei
  （`C:\Windows\Fonts\msyh.ttc`、face 0）→ `msyhl.ttc` → `simhei.ttf`、macOS は PingFang →
  STHeiti、Linux は `/usr/share/fonts/...` の `NotoSansCJK-Regular.ttc`。コレクション
  インデックス付きで読み込むため `.ttc` も使えます。**システムフォントのインストールも同梱も
  しません**: どの候補も読めない場合は埋め込み等幅フォントにフォールバックして描画を続けます。
- どちらのファミリにも egui 内蔵フォントをフォールバックとして残します。

文字サイズは egui の既定より 1 ポイント大きく（本文 13 → 14、小 9 → 10、見出し 18 → 19）、
ログ行は 14 pt。行の高さはフォントのメトリクスから取り、定数では持ちません。

コスト: 埋め込みフォントは実行ファイルの約 15.1 MB（太くしても大きさは変わりません）。
システム UI フォントはバイナリを増やしませんが、システムに CJK サンセリフが無い環境では
UI が等幅表示になります。

## パフォーマンス

開発機：**i7-13700、64 GB RAM、Windows、NVMe**。ファイル：1,073,741,824 バイト、**6,520,152 行**。

| 指標 | 目標 | 実測（中央値） | 結果 |
|---|---|---|---|
| コールドスタート → 最初の操作可能フレーム | < 1.5 s | **0.115 s** | 合格 |
| 1 GB の全索引 | < 6 s | **0.44 s** | 合格 |
| 1 GB リテラル検索（`ERROR`） | < 3 s | **0.64 s**（990,028 件） | 合格 |
| 1 GB 正規表現検索 | 進捗 + キャンセル可能 | **0.28 s**（1,392,360 件） | 合格 |
| ピークメモリ | < 400 MB | **プライベートコミット 49 MB**（ワーキングセットは mmap を含む） | 注記参照 |
| 10 000 行スクロール | 目立つ引っかかりなし | p50 **6.98 ms**、p95 **7.3 ms**、最大 **13.9 ms** | 合格 |
| release 実行ファイル | ≤ 30 MB | **23.6 MB**（24 758 784 バイト、うち 15.1 MB がフォント） | 合格 |

メモリ注記：ワーキングセットには mmap したページが含まれるため 1 GB ファイルでは約 1,063 MB と表示されますが、これは回収可能なページキャッシュです。「< 400 MB」に対応するのはプライベートコミット **約 50 MB** です。

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

## テスト

`cargo test` で、索引（CRLF、最終行、空ファイル、超長行、64 行ブロック境界）、エンコーディング（UTF-8/UTF-16/GBK/Big5/Shift_JIS/Windows-1252、不正バイト、境界で切れた文字）、i18n（キーとプレースホルダの一致、擬似ロケール、フォールバック）、検索（リテラル/正規表現/大小/キャンセル/進捗）、レベル分類、横スクロール（内容幅・`Shift+ホイール` は横のみ・通常ホイールは縦のみ）、
行の詳細（開く/閉じる/切り替え、超長行の全文、不正バイト → `U+FFFD`）、最長行の統計と内容幅の推定・オフセット clamp、
フォントの字形を検証します。

## 言語の追加

1. `locales/en.yml` を `locales/<tag>.yml` にコピー（BCP 47：`de`、`pt-BR`、`zh-TW`…）。`_version: 1` とキー名はそのまま、値だけ翻訳。
2. 英語値の `{placeholder}` をすべて残す（名前一致、位置は自由）。
3. `locales/` に入れて再ビルドするか、exe 隣の `locales/` に置いて上部バーで選択。
4. `cargo test --test i18n` を実行。詳細は [CONTRIBUTING.md](CONTRIBUTING.md)。

## 既知の制限

- **横スクロール幅は推定値**です。索引時に最長行のバイト数を記録し（`max_line_len`）、等幅フォントでは 1 バイト = 1 文字幅として
  幅を見積もります。UTF-8 の日本語・中国語は過大評価になりますが、右側に余白ができるだけで行末が隠れることはありません。
  1 行あたり 32 KiB を超える部分はレイアウトしません（`+N bytes` の注記に置き換え）。詳細パネルはこの制限を受けません。
- minimap、編集、折り返しはありません。
- tail 追従は検索を自動再実行しません（結果は古いと表示）。
- `bold` は明るい色で表現（同梱フォントは Medium のみで太字なし）。
- レベル判定は行頭 160 バイトのみ。
- エンコーディング判定はヒューリスティック。GBK がたまたま有効な UTF-8 なら UTF-8 と表示されます。
- UTF-16/GBK/Big5/Shift_JIS では検索は生バイト、ハイライトはデコード後の UTF-8。CJK の一致が行単位で報告されても、正確なバイト位置でハイライトされないことがあります。
- 同梱フォントは Noto Sans Mono CJK SC のみ。アラビア語/ヘブライ語は字形はあるが**双方向の並べ替えなし**。タイ語/デーヴァナーガリーは字形がない場合があります。
- 実行ファイルの約 3 分の 2 が同梱フォントです。
- mmap したファイルはプロセスのワーキングセットに計上されます。
- release ビルドは `panic = "abort"`。
