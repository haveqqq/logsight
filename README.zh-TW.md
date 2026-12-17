<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  針對 1 GB 以上日誌的極速唯讀檢視器 —— Rust + egui，單一執行檔。
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.en.md">English</a> | 繁體中文 | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a> | <a href="README.de.md">Deutsch</a>
</p>

> 社群翻譯：本文件由專案作者翻譯，歡迎母語者修正。

它只取了 EmEditor 這類工具中「大檔案 + 日誌著色」的那一半——它是檢視器，不是編輯器。

- **mmap 開啟** —— 檔案從不讀進記憶體；首幀約 0.3–0.5 秒出現
- **稀疏行索引** 在背景建立，建立期間已經可以捲動
- 只解碼、著色、排版可見行（galley 快取，不重複排版）
- 等級過濾（含計數）、字面/正規表示式搜尋、「僅符合行」、跟隨尾部
- 內建 syslog / logback / Python / JSONL 高亮，可用 `logsight.toml` 追加規則
- 單一執行檔，無執行階段相依
- **英文 / 簡體中文 / 繁體中文介面** —— 即時切換，預設跟隨系統語言，可從 exe 旁的 `locales/` 目錄載入社群翻譯（無需重新編譯）
- **內建 Noto Sans Mono CJK SC**（OFL 1.1）：拉丁、西里爾、中文、日文、韓文日誌都不會出現方塊，且保持等寬欄位對齊
- 編碼自動辨識，也可手動覆寫：UTF-8、UTF-16LE/BE、GBK、Big5、Shift_JIS、Windows-1252；非法位元組替換為 `U+FFFD`，不會遺失整行
- **水平捲動 + 右側欄** —— 行不換行、行號欄固定；`Shift+滾輪`、`←/→`、`Home/End` 水平捲動，長行上螢幕截斷放寬到 32 KiB；點任意行在右側欄檢視**完整原文**（可選取複製，`Esc` 關閉）
- **密度地圖**（在右側欄）：整份檔案縮成一條縱向色帶，按位置顯示 ERROR/WARN/INFO 聚集密度；點擊或拖曳跳至對應行，目前視窗位置以框標出，下方等級計數與頂欄過濾等效（`Ctrl+]` 開關側欄，拖邊緣調寬）
- **搜尋導覽與跳轉行** —— 搜尋有結果時 `F3` / `Shift+F3` 在符合之間循環跳轉（狀態列顯示第 k / N 個符合，自動捲動到符合行與符合欄）；`Ctrl+G` 或點擊狀態列目前行開啟跳轉行彈窗，`Enter` 確認、`Esc` 取消
- **並排日誌對比（diff）** —— `logsight a.log b.log` 按行比較兩個檔案：行雜湊、裁剪共同前後綴、差異中段跑 Myers；兩個虛擬捲動的面板各有行號，左側刪除紅底、右側新增綠底、修改成對顯示；對比列顯示 `+N / -M / =K`，`F7` / `Shift+F7` 在差異間跳轉，狀態列顯示第 k / K 處差異

- **拖放開啟與 .log 關聯（Windows）** —— 把日誌拖進視窗即開啟（與 `Ctrl+O` 同一條路徑）；一次拖入多個只開啟第一個並在狀態列提示，拖入資料夾給明確提示；Windows 頂欄有「關聯 .log 檔案（僅目前使用者）」開關，點一次寫入 `HKCU\Software\Classes`，再點一次復原（只寫使用者層級，不改預設開啟方式）

## 截圖

release 建置的真實執行截圖（demo 日誌：INFO/WARN/ERROR/DEBUG、JSONL，以及一條 6 KB 長行）：

| 主介面（英文） | 行詳情 |
|---|---|
| ![英文主介面](docs/screenshots/main-en.png) | ![行詳情面板](docs/screenshots/detail-en.png) |
| 等級著色、過濾條、右側欄顯示密度地圖 | 點開 6 KB 長行，右側欄詳情頁顯示完整原文 |

中文介面，以及跟隨尾部暫停時的「N 筆新日誌」按鈕：

| 中文主介面 | 跟隨尾部 |
|---|---|
| ![中文主介面](docs/screenshots/main-zh.png) | ![新日誌按鈕](docs/screenshots/follow-zh.png) |

選中一條 JSONL、右側欄詳情頁列出欄位：[detail-json-zh.png](docs/screenshots/detail-json-zh.png)。

## 建置

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

產物：`target/release/logsight.exe`（約 24 MB，其中約 15.1 MB 是內嵌的中日韓字型）。
需要 Rust 1.95+（edition 2021）。Windows 是主要目標平台；除 RSS 讀取外沒有 Windows 專屬邏輯，
Linux 有回退實作，其它平台顯示 "n/a"。

## 執行

```sh
logsight big.log                       # 開啟檢視器
logsight a.log b.log                   # 並排對比檢視
logsight a.log --bench-diff b.log      # 無介面對比基準（雜湊 + diff 耗時、記憶體）
logsight --toml rules.toml big.log     # 追加高亮規則
logsight --lang zh-CN big.log          # 強制介面語言（auto | en | zh-CN | en-XA）
logsight --follow app.log              # 以跟隨尾部模式啟動
logsight --bench big.log               # 無介面基準（索引/搜尋/記憶體）
logsight --bench-window big.log        # 量測真實冷啟動，列印後結束
logsight --bench-scroll big.log        # 捲動 10 000 行，列印每幀耗時後結束
```

也可以把檔案拖進視窗，或點擊 **開啟**。拖入單一檔案與 `Ctrl+O` 完全一致（同一套編碼偵測、索引與錯誤提示）；一次拖入多個檔案只開啟第一個，狀態列提示「一次只開啟一個檔案」；拖入資料夾或不存在／不可讀的路徑不會開啟任何東西，只在提示列說明原因。平台有回報 hover 時，拖曳懸停會在視窗內顯示「放開以開啟」。

Windows 頂欄另有「關聯 .log 檔案（僅目前使用者）」開關：只寫 `HKCU\Software\Classes`（`LogSight.log` ProgID + `.log\OpenWithProgids` 登記），不動 `HKLM`，也不改你既有的預設開啟方式；再點一次會刪除這些鍵並提示是否已回復原狀。

傳入兩個位置參數會開啟**對比檢視**（`logsight a.log b.log`）。對比在背景執行緒執行（頂欄先顯示
`正在對比檔案…`，接著顯示 `+N / -M / =K`），完成後切到並排面板。既有參數維持單檔案語意：
`--bench`、`--bench-window`、`--bench-scroll` 會忽略第二個路徑；`--follow` 與雙檔案同時出現只給出提示
（跟隨尾部不適用於兩個靜態快照）；`--goto` / `--sidebar` 是單檔案選項。對比檢視裡點**單一檔案檢視**
（或 `Ctrl+O`、或拖入檔案）會離開對比，單獨開啟第一個檔案。

`logsight.toml` 會先找 exe 同目錄，再找目前目錄（可用 `--toml` 覆寫）；範例見 `logsight.toml.example`。

## 介面語言

| | |
|---|---|
| 已內建 | 英文（`en`）、簡體中文（`zh-CN`）、繁體中文（`zh-TW`）、日本語（`ja`）、한국어（`ko`）、Deutsch（`de`） |
| 設定方式 | `logsight.toml` 的 `language`、命令列 `--lang`，或頂欄的**語言**下拉（立即生效，無需重啟） |
| `auto` | 跟隨作業系統介面語言（`sys-locale`），找不到則回退 `en` |
| 額外語言 | 把 `de.yml`（或 `.yaml` / `.json` / `.toml`）放進 exe 旁的 `locales/`；它會按鍵覆寫內建詞條，未提供的鍵回退英文 |

日誌內容永遠不翻譯——只翻譯介面。

想看還有哪些字串沒抽出來，用 `--lang en-XA` 執行：所有已翻譯的標籤會變成 `[!!key!!]`，
仍然顯示英文的就是漏掉的硬編碼。

## 介面

| 區域 | 內容 |
|------|------|
| 頂欄 | 開啟 · 檔案名 + 大小 · 搜尋框 · `Aa`（大小寫） · `.*`（正規表示式） · 僅符合 · 跟隨 · 重載規則 · 側欄開關 · **語言** · **編碼** · **.log 關聯**（Windows，僅目前使用者） |
| 過濾條 | `全部` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` 晶片（含行數）、規則錯誤、提示 |
| 主區域 | 行號（固定不隨水平捲動）+ 虛擬捲動；等級著色；時間戳灰色；JSON 鍵/字串/數字著色；ERROR 行深紅底、左側紅條；底部水平捲軸 |
| 右側欄 · 地圖 | 整份檔案的縱向密度條（ERROR/WARN/INFO 配色），點擊或拖曳跳轉，目前視窗以邊框標出；下方等級計數與頂欄過濾等效；視窗寬度 < 900 px 時預設收起，開關狀態、頁籤與寬度都會記住 |
| 右側欄 · 詳情 | 點擊任意行顯示完整原文（自動換行、可選取複製）、`複製` / `關閉`；合法 JSON 行額外列出欄位（`key / value`，巢狀物件/陣列以緊湊 JSON 顯示，每個欄位可完整複製）；`Esc` 關閉，再點同一行收起 |
| 跳轉行彈窗 | `Ctrl+G` 或點擊狀態列目前行開啟；輸入 1..=總行數，`Enter` 跳轉並選取該行，`Esc` 取消；超過總行數鉗制到最後一行，0 / 負數 / 非數字給出提示並保持彈窗 |
| 狀態列 | 目前行（可點擊跳轉行）/ 可見行 · 編碼 + `自動辨識`/`手動` · 索引進度或耗時 · 符合數 + 目前是第 k / N 個符合 + 掃描耗時 · 工作集 / 私有記憶體 |
| 對比檢視 | `logsight a.log b.log`（只做並排）。頂欄：**單一檔案檢視**、兩個檔名 + 大小、`+新增`（右側檔案）/ `-刪除`（左側檔案）/ `=相同`、`◀` / `▶` 差異跳轉按鈕、語言下拉。主體：左右各半的兩個面板，各有自己的行號欄——左側刪除行紅底、右側新增行綠底，修改行成對顯示（較短一側多出的行按純新增/純刪除顯示），相同行兩側對齊；只解碼、排版可見行；文字在面板邊緣裁切（不做水平捲動），沒有詳情面板。狀態列：第 k / K 處差異、對比耗時、F7 提示 |

快速鍵：`Ctrl+O` 開啟 · `Ctrl+F` 聚焦搜尋 · `F3` 下一個符合 · `Shift+F3` 上一個符合 · `Ctrl+G` 跳轉到行 · `Ctrl+R` 重載規則 · `Ctrl+]` 開關右側欄 · `Esc` 關閉詳情 / 清除搜尋。
對比檢視：`F7` 下一處差異 · `Shift+F7` 上一處差異 · `Ctrl+O` 開啟（離開對比） · `Ctrl+R` 重載規則。差異循環跳轉；第 k / K 處差異從 1 起算，第 0 / K 處表示檢視還在第一處差異之前。
`↑/↓`、`PageUp/PageDown` 縱向捲動；`←/→`、`Home/End`、`Shift+滾輪` 水平捲動（行號欄不動）。

在搜尋框輸入會立即觸發全檔案掃描（無防抖）；掃描期間狀態列顯示進度，結果會替換上一次結果
（上一次掃描被取消）。關閉**僅符合行**時，符合行留在原位，命中處就地高亮。

搜尋有結果時，`F3` / `Shift+F3` 在符合行之間循環前進 / 後退（到末端回到開頭），跳到符合行並選取、捲動到可見位置，同時水平捲動到符合欄；狀態列顯示 `第 k / N 個符合`。搜尋條件變更或檔案被截斷/輪轉時符合位置重置；沒有搜尋詞、沒有結果或仍在掃描時按 `F3` 只在提示列給出提示。`Ctrl+G`（或點擊狀態列目前行）開啟跳轉行彈窗：行號從 1 起算，`Enter` 跳到並選取該行；超過總行數會鉗制到最後一行，0、負數和非數字會保留彈窗並提示輸入範圍；`Esc` 只關閉彈窗，不清空搜尋。

## 設定

```toml
# logsight.toml — 設定與高亮規則共用一個檔案
language = "auto"        # auto | en | zh-CN | zh-TW | locales/ 裡的任意語言

# 使用者規則先於內建規則套用，因此會覆寫內建規則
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
enabled = false          # 選用，預設 true
```

支援的鍵：`name`、`pattern`（正規表示式）、`color`（`#rrggbb` / `#rgb` / `#rrggbbaa`）、
`bold`、`italic`、`background`、`enabled`。
TOML 損壞、顏色非法或正規表示式無效時，過濾條會顯示紅色提示——內建規則繼續運作，不會崩潰。
內建規則涵蓋 ISO/syslog/方括號時間戳、等級關鍵字、JSON 鍵/字串/數字、UUID、IP、
Java 執行緒+logger 名、Python 堆疊框架與引號字串。

## 設計

### 開啟與索引（`src/file.rs`）

對整個檔案做 `mmap`（空檔案用空切片處理），隨後一個長期存活的索引執行緒用 `memchr` 掃描映射並追加索引。

- **索引粒度：每 64 行一個 `u64`**（`LINES_PER_BLOCK`）。定位第 *n* 行時讀取 `starts[n/64]`，
  然後最多走 63 個換行；1 GB / 650 萬行的索引只佔 **0.78 MB**，而不是逐行索引的 52 MB。
- 索引執行緒每 1 MiB 在同一個互斥鎖下發布 `starts`/`total_lines`/各等級計數，UI 可以捲動任何已索引區域。
- 同一趟掃描會從每行前 160 位元組判斷等級並累計計數，供過濾晶片顯示。
- **檔案成長**：透過 `set_data` 把執行緒指向新的映射；索引新尾部之前會回滾上一次未終結的最後一行，
  因此成長中的檔案不會出現重複行號。**截斷/輪轉**會重置索引。
- 編碼只從 64 KiB 樣本判斷一次：**BOM** → **NUL 密度 UTF-16** → **UTF-8 整行校驗**（容忍少量壞位元組）
  → **`chardetng`**（GBK/GB18030、Big5、Shift_JIS、Latin-1 等）→ 最後回退 **UTF-8 lossy**。
  解碼按可見行進行（`Cow<str>`），從不整檔案解碼。
- **編碼下拉**可覆寫目前檔案的猜測；重新解碼幾乎無成本，因為索引存的是位元組偏移；
  只有換行寬度變化（UTF-16 ↔ 其它）才會讓行邊界失效並重建索引。

### 渲染（`src/render.rs`、`src/main.rs`）

`ScrollArea::show_rows` 只給出可見行範圍。對每一行，從 mmap 切片、解碼、跑高亮規則，
生成單一 `LayoutJob`（行號槽 + 樣式化片段 + 搜尋命中底色 + 截斷提示），再繪製 galley。

- Galley 快取在 512 行 FIFO 中，鍵為 `(cache epoch, line)`；規則、檔案或結果集變化時 epoch 遞增。
  來回捲動不會重新排版。
- 超過 **32 KiB** 的行在顯示時截斷，並附 `… (+N bytes not shown)` 提示，避免單一病態長行卡住一幀；詳情面板顯示全文。
- 行號欄與內容分開繪製：內容 galley 依 `x - h_offset` 平移，行號欄固定在原地，水平捲動不會把它帶走。
  內容寬度由索引記錄的最長行位元組數估算（`max_line_len`），不測量每一行。
- 行高固定（`字型行高 + 3`），這是虛擬捲動能精確運作的前提。

### 搜尋（`src/search.rs`）

每個查詢一個可取消的掃描執行緒：

- 用 `memchr` 行走換行（不按行配置，不為整個檔案建 `String`）
- 字面、區分大小寫：`memchr::memmem`（SIMD）
- 字面、忽略大小寫：對首位元組做 ASCII 折疊後用 `memchr2` + `eq_ignore_ascii_case`
- 正規表示式：`regex::bytes` + `case_insensitive`，因此非法 UTF-8（GBK）不會中斷掃描
- 進度按 1 MiB 發布，同一間隔輪詢取消旗標
- 同一趟掃描順便建立等級晶片所需的可見行清單，所以「僅符合」+ 等級過濾只掃一次

跟隨尾部使用 `notify`；收到修改事件後重新映射檔案，索引執行緒從上次偏移繼續。
追加內容時**不會**自動重跑搜尋（狀態列顯示「檔案已成長——結果已過期」）。

### 對比（`src/diff.rs`、`src/main.rs`）

`logsight a.log b.log` 按行比較兩個檔案，從不逐位元組比較：

- **掃描** —— 每個檔案走一遍 `find_nl`（按編碼的換行寬度），裁掉 CRLF 的 CR，每行算一個 64 位元雜湊
  （`hash_line`：8 位元組分塊的 FNV 風格混合，種子混入行長）。雜湊取自**解碼後**的行文字，所以同一段文字
  用兩種編碼也能比出相等，CRLF 與 LF 不算差異。每邊只保留每行的 `u64` 起始偏移（8 位元組/行）用於按需解碼；
  雜湊陣列在 diff 完成後立即釋放。
- **裁剪** —— 在雜湊陣列上比對共同前後綴（O(N)，真實日誌的常見情形），各產生一個 `Equal` hunk；
  純追加、純截斷到此為止，不進 Myers。
- **Myers** —— 差異中段在雜湊切片上跑 Myers O(ND) 最短路徑編輯腳本，trace 按每個 `d` 存視窗：
  `(D+1)² × 4` 位元組而不是 `2·D²`。上限：`MAX_D = 2000` 次編輯（約 16 MB trace、約 400 萬步對角線）
  與 `MAX_STEPS = 200 000 000` 次比較。超過任一上限（或超過 10⁹ 行）不會失敗：中段退化為一個
  `Replace` 區塊並標記 `degraded`，狀態列會提示（「差異過多 — 中間部分以整塊取代顯示」）。無論是否退化，
  前後綴保持精確。
- **hunks** —— 腳本合併為 `Equal { a, b, len }`、`Delete { a, len }`、`Insert { b, len }`、
  `Replace { a, b, del, ins }`；兩個 Equal 之間的一段刪除與新增合成一個 `Replace`（與 Myers 給出的
  順序無關）。`Stats`（`+新增 / -刪除 / =相同`）由 hunks 推出。
- **列映射** —— `side_by_side_rows` 把 hunks 映射為可見列：Equal/Delete/Insert 各佔 `len` 列；
  Replace 佔 `max(del, ins)` 列，`a + i` 配 `b + i`，較短一側留空（超出短側的列，`row_at` 按純
  Insert/Delete 列報告）。`change_rows` 列出每處差異的起始列——即 F7 跳轉的目標、第 k / K 處差異的 K；
  `current_change` 把頂部可見列映射回 k。
- **檢視** —— 主體是一個 `ScrollArea::vertical().show_rows(...)`：只有可見列存在。每邊有自己的
  `RowCache`（按行號索引），捲回去是快取命中；行文字從 mmap 按需解碼（與單檔案檢視相同的 32 KiB 行截斷）。
  任何地方都不保存逐列 `String`；常駐開銷只有兩張偏移表（每檔案 8 位元組/列——兩個 1 GB / 650 萬行檔案約 104 MB）。
- 兩個檔案 mmap 之後對比在背景執行緒（`diff_files`）裡跑，首幀顯示「正在對比檔案…」而不阻塞，
  由 `poll_diff` 取回結果；離開對比時釋放兩個映射和 doc。

### 國際化（`src/i18n.rs`、`locales/`）

`rust-i18n` 在編譯期嵌入 `locales/en.yml`、`locales/zh-CN.yml` 等（`i18n!("locales")`、
`fallback = "en"`），因此二進位檔始終帶完整詞條。啟動時還會載入 exe 旁的 `locales/` 目錄。

- 所有使用者可見文案都走 `i18n::tr("key")` 或 `i18n::tr_args("key", &[("name", value)])`
- 佔位符具名（`{count}`、`{path}`），按名稱替換；UI 中沒有任何字串拼接
- 查找順序：目前語言的執行階段覆寫 → `en` 覆寫 → 內嵌目前語言 → 內嵌 `en`
- 語言解析順序：`language` 設定 → `sys-locale` 系統語言 → `en`；地區標籤按主標籤匹配（`zh-Hant-TW` → `zh-TW`）
- `--lang en-XA` 是偽語言：所有字串變成 `[!!key!!]`，用來暴露仍然硬編碼的標籤

### 字型（`src/fonts.rs`、`assets/fonts/`）

兩套字型，都在啟動時決定：

- **日誌文字** —— Noto Sans Mono CJK SC **Medium**（OFL 1.1，`assets/fonts/LICENSE`）用
  `include_bytes!` 嵌入，註冊為等寬家族的首選字型。半角拉丁/西里爾寬度恰為全角中日韓的一半，
  混排時欄位仍然對齊。上游這個家族只發佈 Regular 與 Bold，所以內建的是可變字型 `wght=500`
  的實例化結果：比 Regular 粗一階，字形與度量不變。
- **介面文字** —— 系統比例中日韓無襯線字型：Windows 先試微軟雅黑（`C:\Windows\Fonts\msyh.ttc`，
  face 0），再試 `msyhl.ttc`、`simhei.ttf`；macOS 先試 PingFang 再試 STHeiti；Linux 試
  `/usr/share/fonts/...` 下的 `NotoSansCJK-Regular.ttc`。讀取時帶上 collection index，`.ttc` 因此可用。
  **不安裝也不打包任何系統字型**：候選路徑全讀不到時，介面回退到內建等寬字型照常繪製。
- 兩個家族都保留 egui 內建字型作為回退。

字級比 egui 預設大 1 點（正文 13 → 14、小字 9 → 10、標題 18 → 19）；日誌行 14 pt，
行高取自字型度量而非常數，所以虛擬捲動仍然精確。

代價：內建字型約佔執行檔 15.1 MB；系統介面字型不佔體積，代價是沒有系統中日韓無襯線字型的
機器上介面會退回等寬。

## 效能

開發機：**i7-13700、64 GB 記憶體、Windows、NVMe**。
檔案：`scripts/gen_log.py --size 1GB` → 1,073,741,824 位元組，**6,520,152 行**。

| # | 指標 | 目標 | 實測（3 次中位數） | 結果 |
|---|------|------|--------------------|------|
| 1 | 冷啟動 → 首幀可互動 | < 1.5 s | **0.115 s** | 通過 |
| 2 | 1 GB 全量索引 | < 6 s | **0.44 s** | 通過 |
| 3 | 1 GB 字面搜尋（`ERROR`） | < 3 s | **0.64 s** → 990,028 命中 | 通過 |
| 3b | 1 GB 正規表示式搜尋 | 有進度、可取消 | **0.28 s** → 1,392,360 命中 | 通過 |
| 4 | 峰值記憶體 | < 400 MB | **私有提交 49 MB**；工作集 1,063 MB（含 mmap 檔案） | 見說明 |
| 5 | 捲動 10 000 行 | 無明顯卡頓 | p50 **6.98 ms**、p95 **7.3 ms**、最大 **13.9 ms** | 通過 |
| 6 | release 執行檔 | ≤ 30 MB | **23.6 MB**（24,758,784 位元組；其中 15.1 MB 為字型） | 通過 |

記憶體說明：工作集包含所有被觸碰過的 mmap 頁，因此 1 GB 檔案在索引+搜尋後顯示約 1,063 MB 的
「RSS」——那些是可回收的頁快取，不是應用程式配置。對應「< 400 MB」意圖的數字是私有提交：**約 50 MB**。

數字產生方式：

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-window D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-scroll D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

### 對比

同一台機器（release 建置，2026-12-16）執行 `logsight a.log --bench-diff b.log`，檔案由
`scripts/gen_log.py` 產生，另一份是改動了若干行的副本。區間為三次執行的最小–最大值：

| 情境 | 行數（a / b） | 掃描（雜湊）a / b | Myers | 總計 | 私有提交峰值 |
|------|---------------|-------------------|-------|------|--------------|
| 100 MB vs 100 MB，7 處共 5 行新增 + 10 行替換 + 3 行刪除 + 2 行追加 | 636 629 / 636 633 | 72.7–74.3 ms / 72.4–73.3 ms | 0.7–0.8 ms | 161.1–163.1 ms | 46.1–46.6 MB |
| 1 GB vs 1 GB，4 處共 1 行替換 + 3 行新增 + 2 行刪除 + 1 行追加 | 6 520 152 / 6 520 154 | 739.0–753.8 ms / 740.3–743.4 ms | 6.2–6.9 ms | 1 510.7–1 603.7 ms | 302.7–303.2 MB |
| 100 MB vs 100 MB，內容完全不同（`--seed 43`） | 636 629 / 636 824 | 72.8–73.7 ms / 72.1–72.9 ms | 9.0–9.6 ms（降級為一個 Replace 區塊） | 174.4–175.6 ms | 57.1 MB |

掃描佔大宗：每列 8 位元組起始偏移 + 8 位元組雜湊，其餘全是整數雜湊比較。1 GB 這一對私有提交峰值約
303 MB（掃描期間兩份 650 萬列的雜湊陣列加偏移表，視窗開啟前雜湊已釋放），總耗時仍只有 1.6 秒——
只要這點記憶體可接受，1 GB 檔案也能直接對比。`--bench-diff` 還會用無介面 egui 上下文走真實繪製路徑
排版前 60 列並排檢視：100 MB 這一對為 7.5–7.8 ms。對比執行的原始輸出在 [`docs/bench.txt`](docs/bench.txt) 末尾。

## 測試

```sh
cargo test
```

涵蓋：索引偏移與行號、CRLF、最後一行無換行、空檔案、超長單行、64 行區塊邊界；
UTF-8/UTF-16/GBK/Big5/Shift_JIS/Windows-1252 偵測與解碼；非法位元組 → `U+FFFD`；
i18n 鍵與佔位符對齊、偽語言、語言解析順序；字面/正規表示式搜尋、取消、進度；
等級分類；水平捲動（內容寬於視窗、`Shift+滾輪` 只捲橫向、普通滾輪只捲縱向）；
行詳情（開/關/切換、超長行全文、非法位元組 → `U+FFFD`）、最長行統計與內容寬度估算/偏移 clamp；
日誌對比（`tests/diff.rs`：相同檔案、純新增/純刪除、替換、空檔案、前後綴裁剪、雜湊敏感性、Myers 編輯上限與降級、列映射、
`scan_lines`/`line_bytes`、10 萬行與 8 萬行大輸入、300 組隨機編輯一致性）；
字型包含中日韓/西里爾/拉丁字形。

## 新增語言

1. 複製 `locales/en.yml` 為 `locales/<tag>.yml`（BCP 47：`de`、`pt-BR`、`zh-TW`……）。
   保留 `_version: 1` 與鍵名，只翻譯值。
2. 保留英文值裡的每個 `{placeholder}`——名稱相同，位置隨意。
3. 把檔案放進 `locales/` 重新編譯，或放進 `logsight.exe` 旁的 `locales/` 並在頂欄選擇語言。
4. 執行 `cargo test --test i18n`。完整流程見 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 已知限制

- **檔案關聯只登記到「開啟方式」，不改預設應用程式**：寫入 `HKCU\Software\Classes` 後，`.log` 的預設處理程式仍是你原本的應用程式；要讓雙擊直接進 LogSight，得自己在系統裡選一次。檔案總管有時要重新整理視窗才看得到新的「開啟方式」項目。拖曳懸停提示取決於平台是否回報 hover；Windows 以 `WM_DROPFILES` 在落下時直接投遞，因此 Windows 看不到該提示。
- **對比檢視只做並排**（沒有統一/unified 模式），不做水平捲動（長行在面板邊緣裁切），也沒有搜尋、等級過濾和詳情面板。
  它比較的是靜態快照：跟隨尾部、`--goto`、`--sidebar` 都不適用；回到單檔案檢視的方式只有**單一檔案檢視**
  （開啟第一個檔案）、`Ctrl+O` 或拖入檔案。差異只按 `Delete`/`Insert`/`Replace` 顯示，不做行內（字元級）高亮。
- **對比的限制。** 列按 64 位元雜湊比較，雜湊碰撞會把兩列不同內容顯示為相同（機率 ≈ n²/2⁶⁵）。
  編輯距離超過 2000 或搜尋超過 2·10⁸ 次比較時，差異中段顯示為一個 `Replace` 區塊，狀態列提示已降級。
  記憶體隨列數線性成長：偏移表每檔案 8 位元組/列，比較期間雜湊再佔 8 位元組/列（兩個 1 GB / 650 萬行日誌峰值約
  303 MB 私有提交；超過 10⁹ 列立即降級）——1 GB 檔案沒問題，真正的邊界是本機可用記憶體。
- **水平捲動範圍是估算值**：索引時記錄最長行的位元組數（`max_line_len`），等寬字型下按「一位元組一格」估算寬度；
  UTF-8 中文會被高估，多出來的只是右側一點空白，不會藏住行尾。行上螢幕時超過 32 KiB 的部分不排版（以 `+N bytes` 提示代替），詳情面板不受此限。
- **沒有 minimap、沒有編輯、不自動換行**。
- 跟隨尾部不會自動重跑目前搜尋/過濾；狀態列會把結果標記為過期。
- `bold` 用提亮顏色表現，而不是更粗的字形：內建字型只有 Medium 一檔，沒有內建 Bold。
- 等級分類只看每行前 160 位元組。
- 編碼辨識是啟發式：位元組恰好是合法 UTF-8 的 GBK 檔案會被當作 UTF-8；很短的樣本可能有歧義。
- 對 UTF-16/GBK/Big5/Shift_JIS 檔案，行內搜尋高亮作用於解碼後的 UTF-8 文字，而搜尋本身掃描原始位元組；
  中文命中可能被回報在某行，但不會在精確位元組偏移處高亮。
- 內建字型只有 Noto Sans Mono CJK SC Medium（介面另外優先使用系統比例字型）；阿拉伯/希伯來文字有字形但**沒有雙向重排**；泰語/天城文可能缺字形。
- 可執行檔三分之二是內嵌中日韓字型；介面字型來自系統，讀不到時回退內建等寬。
- mmap 的檔案會計入行程工作集。
- release 建置使用 `panic = "abort"`。
