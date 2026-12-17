<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  面向 1 GB 以上日志的极速只读查看器 —— Rust + egui，单文件可执行程序。
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.en.md">English</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a> | <a href="README.de.md">Deutsch</a>
</p>

它只取了 EmEditor 这类工具里“大文件 + 日志着色”的那一半——它是查看器，不是编辑器。

- **mmap 打开** —— 文件从不读进内存；首帧约 0.3–0.5 秒出现
- **稀疏行索引** 在后台构建，构建期间已经可以滚动
- 只解码、着色、排版可见行（galley 缓存，不重复排版）
- 级别过滤（带计数）、字面/正则搜索、“仅匹配行”、跟随尾部
- 内置 syslog / logback / Python / JSONL 高亮，可用 `logsight.toml` 追加规则
- 单文件可执行，无运行时依赖
- **英文 / 简体中文界面** —— 即时切换，默认跟随系统语言，可从 exe 旁的 `locales/` 目录加载社区翻译（无需重新编译）
- **内置 Noto Sans Mono CJK SC**（OFL 1.1）：拉丁、西里尔、中文、日文、韩文日志都不会出现方块，且保持等宽列对齐
- 编码自动识别，也可手动覆盖：UTF-8、UTF-16LE/BE、GBK、Big5、Shift_JIS、Windows-1252；非法字节替换为 `U+FFFD`，不会丢整行
- **横向滚动 + 右侧栏** —— 行不换行、行号栏固定；`Shift+滚轮`、`←/→`、`Home/End` 横向滚动，长行上屏截断放宽到 32 KiB；点任意行在右侧栏查看**完整原文**（可选中复制，`Esc` 关闭）
- **密度地图**（在右侧栏）：整份文件缩成一条竖向色带，按位置显示 ERROR/WARN/INFO 聚集密度；点击或拖拽跳转到对应行，当前视口位置有框标出，下方级别计数与顶栏过滤等效（`Ctrl+]` 开关侧栏，拖边缘调宽）
- **搜索导航与跳转行** —— 搜索有结果时 `F3` / `Shift+F3` 在命中之间循环跳转（状态栏显示第 k / N 个命中，自动滚动到命中行与命中列）；`Ctrl+G` 或点击状态栏当前行打开跳转行弹窗，`Enter` 确认、`Esc` 取消
- **并排日志对比（diff）** —— `logsight a.log b.log` 按行比较两个文件：行哈希、裁剪公共前后缀、差异中段跑 Myers；两个虚拟滚动的面板各有行号，左侧删除红底、右侧新增绿底、修改成对显示；对比条显示 `+N / -M / =K`，`F7` / `Shift+F7` 在差异间跳转，状态栏显示第 k / K 处差异

- **拖放打开与 .log 关联（Windows）** —— 把日志拖进窗口即打开（与 `Ctrl+O` 同一条路径）；一次拖入多个只打开第一个并在状态栏提示，拖入文件夹给明确提示；Windows 顶栏有「关联 .log 文件（仅当前用户）」开关，点一次写入 `HKCU\Software\Classes`，再点一次撤销（只写用户级，不改默认打开方式）

## 截图

release 构建的真实运行截图（demo 日志：INFO/WARN/ERROR/DEBUG、JSONL，以及一条 6 KB 长行）：

| 主界面（英文） | 行详情 |
|---|---|
| ![英文主界面](docs/screenshots/main-en.png) | ![行详情面板](docs/screenshots/detail-en.png) |
| 级别着色、过滤条、右侧栏显示密度地图 | 点开 6 KB 长行，右侧栏详情页显示完整原文 |

中文界面，以及跟随尾部暂停时的「N 条新日志」按钮：

| 中文主界面 | 跟随尾部 |
|---|---|
| ![中文主界面](docs/screenshots/main-zh.png) | ![新日志按钮](docs/screenshots/follow-zh.png) |

选中一条 JSONL、右侧栏详情页列出字段：[detail-json-zh.png](docs/screenshots/detail-json-zh.png)。

拖放打开与 Windows 文件关联（仅当前用户）：拖入 `.log` 直接打开（与 `Ctrl+O` 同一条路径）；顶栏「关联 .log 文件」开关点一次写入 `HKCU\Software\Classes`，再点一次撤销（撤销后的状态见 [assoc-off-zh.png](docs/screenshots/assoc-off-zh.png)）。

| 关联开关（已写入） | 拖入 .log 即打开 |
|---|---|
| ![关联开关](docs/screenshots/assoc-on-zh.png) | ![拖放打开](docs/screenshots/drop-open-zh.png) |

## 构建

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

产物：`target/release/logsight.exe`（约 24 MB，其中约 15.1 MB 是内嵌的中日韩字体）。
需要 Rust 1.95+（edition 2021）。Windows 是主要目标平台；除 RSS 读取外没有 Windows 专属逻辑，
Linux 有回退实现，其它平台显示 "n/a"。

## 运行

```sh
logsight big.log                       # 打开查看器
logsight a.log b.log                   # 并排对比视图
logsight a.log --bench-diff b.log      # 无头对比基准（哈希 + diff 耗时、内存）
logsight --toml rules.toml big.log     # 追加高亮规则
logsight --lang zh-CN big.log          # 强制界面语言（auto | en | zh-CN | zh-TW | ja | ko | de | en-XA）
logsight --follow app.log              # 以跟随尾部模式启动
logsight --bench big.log               # 无头基准（索引/搜索/内存）
logsight --bench-window big.log        # 测量真实冷启动，打印后退出
logsight --bench-scroll big.log        # 滚动 10 000 行，打印每帧耗时后退出
```

也可以把文件拖进窗口，或点击 **打开**。拖入单个文件与 `Ctrl+O` 完全一致（同一套编码检测、索引与错误提示）；一次拖入多个文件只打开第一个，状态栏提示「一次只打开一个文件」；拖入文件夹或不存在／不可读的路径不会打开任何东西，只在提示栏说明原因。支持悬停事件的平台上，拖拽悬停时窗口内显示「松开以打开」。

Windows 顶栏另有「关联 .log 文件（仅当前用户）」开关：只写 `HKCU\Software\Classes`（`LogSight.log` ProgID + `.log\OpenWithProgids` 登记），不动 `HKLM`，也不改你已有的默认打开方式；再点一次删除这些键并提示是否已恢复原状。

传入两个位置参数会打开**对比视图**（`logsight a.log b.log`）。对比在后台线程运行（顶栏先显示
`正在对比文件…`，随后显示 `+N / -M / =K`），完成后切到并排面板。已有参数保持单文件语义：
`--bench`、`--bench-window`、`--bench-scroll` 会忽略第二个路径；`--follow` 与双文件同时出现只给出提示
（跟随尾部不适用于两个静态快照）；`--goto` / `--sidebar` 是单文件选项。对比视图里点**单文件视图**
（或 `Ctrl+O`、或拖入文件）会退出对比，单独打开第一个文件。

`logsight.toml` 会先找 exe 同目录，再找当前目录（可用 `--toml` 覆盖）；示例见 `logsight.toml.example`。

## 界面语言

| | |
|---|---|
| 已内置 | 英文（`en`）、简体中文（`zh-CN`）、繁體中文（`zh-TW`）、日本語（`ja`）、한국어（`ko`）、Deutsch（`de`） |
| 设置方式 | `logsight.toml` 的 `language`、命令行 `--lang`，或顶栏的**语言**下拉（立即生效，无需重启） |
| `auto` | 跟随操作系统界面语言（`sys-locale`），找不到则回退 `en` |
| 额外语言 | 把 `de.yml`（或 `.yaml` / `.json` / `.toml`）放进 exe 旁的 `locales/`；它按键覆盖内置词条，未提供的键回退英文 |

日志内容永远不翻译——只翻译界面。

想看还有哪些字符串没抽出来，用 `--lang en-XA` 运行：所有已翻译的标签会变成 `[!!key!!]`，
仍然显示英文的就是漏掉的硬编码。

## 界面

| 区域 | 内容 |
|------|------|
| 顶栏 | 打开 · 文件名 + 大小 · 搜索框 · `Aa`（大小写） · `.*`（正则） · 仅匹配 · 跟随 · 重载规则 · 侧栏开关 · **语言** · **编码** · **关联 .log**（Windows，仅当前用户） |
| 过滤条 | `全部` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` 芯片（带行数）、规则错误、提示 |
| 主区域 | 行号（固定不随横向滚动）+ 虚拟滚动；级别着色；时间戳灰色；JSON 键/字符串/数字着色；ERROR 行深红底、左侧红条；底部横向滚动条 |
| 右侧栏 · 地图 | 整份文件的竖向密度条（ERROR/WARN/INFO 配色），点击或拖拽跳转，当前视口用边框标出；下方级别计数与顶栏过滤等效；窗口宽度 < 900 px 时默认收起，开关状态、页签与宽度都会记住 |
| 右侧栏 · 详情 | 点击任意行显示完整原文（自动换行、可选中复制）、`复制` / `关闭`；合法 JSON 行额外列出字段（`key / value`，嵌套对象/数组以紧凑 JSON 显示，每个字段可完整复制）；`Esc` 关闭，再点同一行收起 |
| 跳转行弹窗 | `Ctrl+G` 或点击状态栏当前行打开；输入 1..=总行数，`Enter` 跳转并选中该行，`Esc` 取消；超过总行数钳制到最后一行，0 / 负数 / 非数字给出提示并保持弹窗 |
| 状态栏 | 当前行（可点击跳转行）/ 可见行 · 编码 + `自动识别`/`手动` · 索引进度或耗时 · 匹配数 + 当前是第 k / N 个命中 + 扫描耗时 · 工作集 / 私有内存 |
| 对比视图 | `logsight a.log b.log`（只做并排）。顶栏：**单文件视图**、两个文件名 + 大小、`+新增`（右侧文件）/ `-删除`（左侧文件）/ `=相同`、`◀` / `▶` 差异跳转按钮、语言下拉。主体：左右各半的两个面板，各有自己的行号栏——左侧删除行红底、右侧新增行绿底，修改行成对显示（较短一侧多出的行按纯新增/纯删除显示），相同行两侧对齐；只解码、排版可见行；文本在面板边缘裁切（不做横向滚动），没有详情面板。状态栏：第 k / K 处差异、对比耗时、F7 提示 |

快捷键：`Ctrl+O` 打开 · `Ctrl+F` 聚焦搜索 · `F3` 下一个命中 · `Shift+F3` 上一个命中 · `Ctrl+G` 跳转到行 · `Ctrl+R` 重载规则 · `Ctrl+]` 开关右侧栏 · `Esc` 关闭详情 / 清空搜索。
对比视图：`F7` 下一处差异 · `Shift+F7` 上一处差异 · `Ctrl+O` 打开（退出对比） · `Ctrl+R` 重载规则。差异循环跳转；第 k / K 处差异从 1 起算，第 0 / K 处表示视图还在第一处差异之前。
`↑/↓`、`PageUp/PageDown` 纵向滚动；`←/→`、`Home/End`、`Shift+滚轮` 横向滚动（行号栏不动）。

在搜索框输入会立即触发全文件扫描（无防抖）；扫描期间状态栏显示进度，结果会替换上一次结果
（上一次扫描被取消）。关闭**仅匹配行**时，匹配行留在原位，命中处就地高亮。

搜索有结果时，`F3` / `Shift+F3` 在命中行之间循环前进 / 后退（到末尾回到开头），跳到命中行并选中、滚动到可见位置，同时横向滚动到命中列；状态栏显示 `第 k / N 个命中`。搜索条件变化或文件被截断/轮转时命中位置重置；没有搜索词、没有结果或仍在扫描时按 `F3` 只在提示栏给出提示。`Ctrl+G`（或点击状态栏当前行）打开跳转行弹窗：行号按 1 起算，`Enter` 跳到并选中该行；超过总行数会钳制到最后一行，0、负数和非数字会保留弹窗并提示输入范围；`Esc` 只关闭弹窗，不清空搜索。

## 配置

```toml
# logsight.toml — 设置与高亮规则共用一个文件
language = "auto"        # auto | en | zh-CN | zh-TW | ja | ko | de | locales/ 里的任意语言

# 用户规则先于内置规则应用，因此会覆盖内置规则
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
enabled = false          # 可选，默认 true
```

支持的键：`name`、`pattern`（正则）、`color`（`#rrggbb` / `#rgb` / `#rrggbbaa`）、
`bold`、`italic`、`background`、`enabled`。
TOML 损坏、颜色非法或正则无效时，过滤条会显示红色提示——内置规则继续工作，不会崩溃。
内置规则覆盖 ISO/syslog/方括号时间戳、级别关键字、JSON 键/字符串/数字、UUID、IP、
Java 线程+logger 名、Python 栈帧与引号字符串。

## 设计

### 打开与索引（`src/file.rs`）

对整个文件做 `mmap`（空文件用空切片处理），随后一个长期存活的索引线程用 `memchr` 扫描映射并追加索引。

- **索引粒度：每 64 行一个 `u64`**（`LINES_PER_BLOCK`）。定位第 *n* 行时读取 `starts[n/64]`，
  然后最多走 63 个换行；1 GB / 650 万行的索引只占 **0.78 MB**，而不是逐行索引的 52 MB。
- 索引线程每 1 MiB 在同一个互斥锁下发布 `starts`/`total_lines`/各级别计数，UI 可以滚动任何已索引区域。
  读取 `total_lines` 以下的行始终是安全的。
- 同一趟扫描会从每行前 160 字节判断级别并累计计数，供过滤芯片显示（不需要单独统计）。
- **文件增长**：通过 `set_data` 把线程指向新的映射。索引新尾部之前会回滚上一次未终结的最后一行，
  因此增长中的文件不会出现重复行号。**截断/轮转**会重置索引。
- 编码只从 64 KiB 样本判断一次，顺序为：**BOM**（UTF-8 / UTF-16LE / UTF-16BE）
  → **NUL 密度 UTF-16**（无 BOM 的 UTF-16 ASCII 日志在字节层面是合法 UTF-8、但充满 NUL，
  所以必须排在 UTF-8 判断之前）→ **UTF-8** 整行校验（容忍少量坏字节：一条 UTF-8 日志里的单个坏字节
  不能被误判成旧代码页而变成乱码）→ **`chardetng`**（GBK/GB18030、Big5、Shift_JIS、Latin-1 等）
  → 最后回退 **UTF-8 lossy**。解码按可见行进行（`Cow<str>`），从不整文件解码。
- **编码下拉**可覆盖当前文件的猜测。重新解码几乎无成本，因为索引存的是字节偏移；
  只有换行宽度变化（UTF-16 ↔ 其它）才会让行边界失效，也只有那时才重建索引。
  状态栏始终显示当前编码，以及它是自动识别还是手动选择。

### 渲染（`src/render.rs`、`src/main.rs`）

`ScrollArea::show_rows` 只给出可见行范围。对每一行，从 mmap 切片、解码、跑高亮规则，
生成单个 `LayoutJob`（行号槽 + 样式化片段 + 搜索命中底色 + 截断提示），再绘制 galley。

- Galley 缓存在 512 行 FIFO 中，键为 `(cache epoch, line)`；规则、文件或结果集变化时 epoch 递增。
  来回滚动不会重新排版。
- 超过 **32 KiB** 的行在显示时截断，并附 `… (+N bytes not shown)` 提示，避免单条病态长行卡住一帧；详情面板显示全文。
- 行号栏与内容分开绘制：内容 galley 按 `x - h_offset` 平移，行号栏固定在原地，因此横向滚动不会把它带走。
  内容宽度由索引记录的最长行字节数估算（见 `max_line_len`），不测量每一行。
- 行高固定（`字体行高 + 3`），这是虚拟滚动能精确工作的前提。

### 搜索（`src/search.rs`）

每个查询一个可取消的扫描线程：

- 用 `memchr` 行走换行（不按行分配，不为整个文件建 `String`）
- 字面量、区分大小写：`memchr::memmem`（SIMD）
- 字面量、忽略大小写：对首字节做 ASCII 折叠后用 `memchr2` + `eq_ignore_ascii_case`
- 正则：`regex::bytes` + `case_insensitive`，因此非法 UTF-8（GBK）不会中断扫描
- 进度按 1 MiB 发布，同一间隔轮询取消标志
- 同一趟扫描顺便构建级别芯片所需的可见行列表，所以“仅匹配” + 级别过滤只扫一次

跟随尾部使用 `notify`；收到修改事件后重新映射文件，索引线程从上次偏移继续。
追加内容时**不会**自动重跑搜索（状态栏显示“文件已增长——结果已过期”），
因为在每次追加时重扫几 GB 比不做还糟。

### 对比（`src/diff.rs`、`src/main.rs`）

`logsight a.log b.log` 按行比较两个文件，从不逐字节比较：

- **扫描** —— 每个文件走一遍 `find_nl`（按编码的换行宽度），裁掉 CRLF 的 CR，每行算一个 64 位哈希
  （`hash_line`：8 字节分块的 FNV 风格混合，种子混入行长）。哈希取自**解码后**的行文本，所以同一段文本
  用两种编码也能比出相等，CRLF 与 LF 不算差异。每边只保留每行的 `u64` 起始偏移（8 字节/行）用于按需解码；
  哈希数组在 diff 完成后立即释放。
- **裁剪** —— 在哈希数组上匹配公共前缀与后缀（O(N)，真实日志的常见情形），各生成一个 `Equal` hunk；
  纯追加、纯截断到此为止，不进 Myers。
- **Myers** —— 差异中段在哈希切片上跑 Myers O(ND) 最短编辑脚本，trace 按每个 `d` 存窗口：
  `(D+1)² × 4` 字节而不是 `2·D²`。上限：`MAX_D = 2000` 次编辑（约 16 MB trace、约 400 万步对角线）
  与 `MAX_STEPS = 200 000 000` 次比较。超过任一上限（或超过 10⁹ 行）不会失败：中段退化成一个
  `Replace` 块并标记 `degraded`，状态栏会提示（“差异过多 — 中间部分按整块替换显示”）。无论是否退化，
  前缀与后缀保持精确。
- **hunks** —— 脚本合并为 `Equal { a, b, len }`、`Delete { a, len }`、`Insert { b, len }`、
  `Replace { a, b, del, ins }`；两个 Equal 之间的一段删除与新增合成一个 `Replace`（与 Myers 给出的
  顺序无关）。`Stats`（`+新增 / -删除 / =相同`）由 hunks 推出。
- **行映射** —— `side_by_side_rows` 把 hunks 映射为可视行：Equal/Delete/Insert 各占 `len` 行；
  Replace 占 `max(del, ins)` 行，`a + i` 配 `b + i`，较短一侧留空（超出短侧的行，`row_at` 按纯
  Insert/Delete 行报告）。`change_rows` 列出每处差异的起始行——即 F7 跳转的目标、第 k / K 处差异
  的 K；`current_change` 把顶部可见行映射回 k。
- **视图** —— 主体是一个 `ScrollArea::vertical().show_rows(...)`：只存在可见行。每边有自己的
  `RowCache`（按行号索引），滚回去是缓存命中；行文本从 mmap 按需解码（与单文件视图相同的 32 KiB 行截断）。
  任何地方都不保存逐行 `String`；常驻开销只有两张偏移表（每文件 8 字节/行——两个 1 GB / 650 万行文件约 104 MB）。
- 两个文件 mmap 之后对比在后台线程（`diff_files`）里跑，首帧显示“正在对比文件…”而不阻塞，
  由 `poll_diff` 取回结果；退出对比时释放两个映射和 doc。

### 国际化（`src/i18n.rs`、`locales/`）

`rust-i18n` 在编译期嵌入 `locales/en.yml` 与 `locales/zh-CN.yml`（`i18n!("locales")`、
`fallback = "en"`），因此二进制始终带完整词条。启动时还会加载 exe 旁的 `locales/` 目录，
这就是“加翻译不用重新编译”的方式。

- 所有用户可见文案都走 `i18n::tr("key")` 或 `i18n::tr_args("key", &[("name", value)])`；
  查找 id 是键，不是英文句子
- 占位符具名（`{count}`、`{path}`），按名称替换，翻译可以调整顺序；UI 中没有任何字符串拼接
- 每个键的查找顺序：当前语言的运行时覆盖 → `en` 运行时覆盖 → 内嵌当前语言 → 内嵌 `en`；
  任何地方都不存在的键会原样显示，不会 panic
- 语言解析顺序：`language` 设置（`logsight.toml` / `--lang` / 下拉）→ `sys-locale` 系统语言 → `en`；
  地区标签按主子标签匹配（`zh-Hant-TW` → `zh-CN`）
- 切换语言在下一帧生效；只丢弃行 galley 缓存（“未显示 N 字节”提示已翻译且位于缓存 galley 内）
- `--lang en-XA` 是伪语言：所有字符串变成 `[!!key!!]`，用来暴露仍然硬编码的标签

### 字体（`src/fonts.rs`、`assets/fonts/`）

两套字体，都在启动时确定：

- **日志文本** —— Noto Sans Mono CJK SC **Medium**（OFL 1.1，`assets/fonts/LICENSE`）用
  `include_bytes!` 嵌入，注册为等宽家族的**首选字体**。半角拉丁/西里尔宽度恰为全角中日韩的一半，
  混排时列仍然对齐。上游这个家族只发布 Regular 与 Bold，所以内置的是可变字体 `wght=500`
  的实例化结果：比 Regular 粗一档，字形与度量不变。
- **界面文本** —— 系统比例中日韩无衬线字体。Windows 先试微软雅黑（`C:\Windows\Fonts\msyh.ttc`，
  face 0），再试 `msyhl.ttc`、`simhei.ttf`；macOS 先试 PingFang 再试 STHeiti；Linux 试
  `/usr/share/fonts/...` 下的 `NotoSansCJK-Regular.ttc`。读取时带上 collection index，`.ttc` 因此可用。
  **不安装也不打包任何系统字体**：候选路径全部读不到时，界面回退到内置等宽字体照常渲染，
  代码只探测路径、从不写入系统。
- 两个家族都保留 egui 内置字体作为回退（符号、emoji、上面两套字体覆盖不到的字符）。

字号比 egui 默认大 1 点（正文 13 → 14、小字 9 → 10、标题 18 → 19）；日志行 14 pt，
行高取自字体度量而不是常量，所以虚拟滚动仍然精确。

代价：内嵌字体约占可执行文件 15.1 MB，加粗一档并没有让它变大；系统界面字体不占体积，
代价是没有系统中日韩无衬线字体的机器上界面会退回等宽（见下方体积说明）。

## 性能

在开发机上测得：**i7-13700、64 GB 内存、Windows、NVMe**。
文件：`scripts/gen_log.py --size 1GB` → 1,073,741,824 字节，**6,520,152 行**（约 165 B/行，
5% ERROR/WARN，每 20 000 行有一条 12 KB 的长行）。

| # | 指标 | 目标 | 实测（3 次中位数） | 结果 |
|---|------|------|--------------------|------|
| 1 | 冷启动 → 首帧可交互（真实窗口，含字体加载） | < 1.5 s | **0.115 s**（0.112–0.116 s；v1：0.19–0.32 s） | 通过 |
| 2 | 1 GB 全量索引 | < 6 s | **0.44 s**（0.438–0.440 s；v1：0.80–0.85 s） | 通过 |
| 3 | 1 GB 字面搜索（`ERROR`，忽略大小写） | < 3 s | **0.64 s**（0.634–0.655 s；v1：1.04–1.05 s）→ 990,028 命中 | 通过 |
| 3b | 1 GB 正则搜索（`\b(ERROR\|WARN)\b`） | 有进度、可取消 | **0.28 s**（0.283–0.291 s；v1：0.46–0.53 s）→ 1,392,360 命中 | 通过 |
| 4 | 峰值内存 | < 400 MB | **私有提交 49 MB**（v1：49 MB）；工作集 1,063 MB，其中约 1,024 MB 是 mmap 的文件 | 见说明 |
| 5 | 滚动 10 000 行 | 无明显卡顿 | 每帧 p50 **6.98 ms**、p95 **7.3 ms**、最大 **13.9 ms**（v1：p50 7.0、p95 8–12、最大 15.4）；5,208 行/秒 | 通过 |
| 6 | release 可执行文件 | ≤ 30 MB | **23.6 MB**（24,758,784 字节；v1：7.2 MB）——其中 15.1 MB 是内嵌中日韩字体 | 通过 |

以上数字来自 i18n/编码版本，并与同一台机器、同一个 1 GB 文件上的 v1 记录对比
（见 [`docs/bench.txt`](docs/bench.txt)）：每条重新测量的路径都不高于 v1，
因此“无性能回退（±15%）”预算没有被消耗。这次变更唯一的真实代价是可执行文件体积：
15.1 MB 字体换来中日韩/西里尔覆盖，且不依赖系统字体。

`--bench` 还会打印：

- `open (mmap)` —— 0.1 ms
- `first screen` —— 12–17 ms，走真实渲染路径解码 + 高亮 + 排版前 60 行（无头 egui 上下文，无 GPU/窗口）
- `index check` —— **101,877 块 × 64 行全量校验，0 处不一致**：每个稀疏块边界都验证严格递增且恰好跨 64 行。
  这条保护能捕获块表错位（开发中确实捕获过：重复的 `starts[0]` 让第一次发布之后的每个块都偏移，
  高行号显示错误文本——见 `tests/index.rs::block_offsets_stay_aligned_across_publish_boundaries`）。

内存说明（不是指标口径变化）：工作集包含所有被触摸过的 mmap 页，所以 1 GB 文件在索引+搜索结束后
显示约 1,063 MB 的“RSS”——那些是可回收的页缓存，不是应用分配。
对应“< 400 MB”意图（内存中的索引加进程自己拥有的全部）的数字是私有提交：**约 50 MB**，
其中行索引 0.78 MB，其余主要是两个搜索结果向量（99 万 + 139 万命中 × 8 字节）
以及 egui 上下文、字体图集与 galley 缓存。两个数字都由 `--bench` 打印，读者可自行判断，不必只信一个数。

数字的生成方式：

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-window D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-scroll D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

`--bench` 打印行数、mmap 打开时间、索引时间、解码+高亮+排版前 60 行的时间（无头 egui，无 GPU）、
字面与正则搜索时间及命中数、内存。`--bench-window` 打开真实窗口，打印从进程启动到首帧绘制的
`FIRST_FRAME_MS=`，然后关闭。`--bench-scroll` 在真实窗口里以 40 行/帧滚动 10 000 行并打印每帧耗时——
这条路径正是用户实际操作：新行出现、解码、高亮、排版一次，之后从 galley 缓存取用。
上面引用的每次运行原始输出都在 [`docs/bench.txt`](docs/bench.txt)。

### 对比

同一台机器（release 构建，2026-12-16）运行 `logsight a.log --bench-diff b.log`，文件由
`scripts/gen_log.py` 生成，另一份是改动了若干行的副本。区间为三次运行的最小–最大值：

| 场景 | 行数（a / b） | 扫描（哈希）a / b | Myers | 总计 | 私有提交峰值 |
|------|---------------|-------------------|-------|------|--------------|
| 100 MB vs 100 MB，7 处共 5 行新增 + 10 行替换 + 3 行删除 + 2 行追加 | 636 629 / 636 633 | 72.7–74.3 ms / 72.4–73.3 ms | 0.7–0.8 ms | 161.1–163.1 ms | 46.1–46.6 MB |
| 1 GB vs 1 GB，4 处共 1 行替换 + 3 行新增 + 2 行删除 + 1 行追加 | 6 520 152 / 6 520 154 | 739.0–753.8 ms / 740.3–743.4 ms | 6.2–6.9 ms | 1 510.7–1 603.7 ms | 302.7–303.2 MB |
| 100 MB vs 100 MB，内容完全不同（`--seed 43`） | 636 629 / 636 824 | 72.8–73.7 ms / 72.1–72.9 ms | 9.0–9.6 ms（降级为一个 Replace 块） | 174.4–175.6 ms | 57.1 MB |

扫描占大头：每行 8 字节起始偏移 + 8 字节哈希，其余全是整数哈希比较。1 GB 这一对私有提交峰值约
303 MB（扫描期间两份 650 万行的哈希数组加偏移表，窗口打开前哈希已释放），总耗时仍只有 1.6 秒——
只要这点内存可接受，1 GB 文件也能直接对比。`--bench-diff` 还会用无头 egui 上下文走真实绘制路径
排版前 60 行并排视图：100 MB 这一对为 7.5–7.8 ms。对比运行的原始输出在 [`docs/bench.txt`](docs/bench.txt) 末尾。

## 测试

```sh
cargo test
```

- `tests/index.rs` —— 偏移与行号、CRLF、最后一行无换行、空文件、空行、超长单行、64 行块边界、部分构建的索引
- `tests/encoding.rs` —— UTF-8（普通/BOM/多字节）、UTF-16LE、UTF-16BE、GBK 的识别与解码
- `tests/encoding_fixtures.rs` —— 为所有支持编码生成内存 fixture（UTF-8 ± BOM、UTF-16LE/BE ± BOM、GBK、Big5、Shift_JIS、Windows-1252），
  混合文字 UTF-8、非法字节 → `U+FFFD`、在行边界截断的多字节字符、在字符中间截断的样本、
  手动覆盖后重新解码且不重建索引，以及“任意字节都不会让编码处理 panic”
- `tests/i18n.rs` —— en/zh-CN 键集合必须完全一致、每个键的占位符集合必须一致、
  每个键在每种语言都能解析（永不回退成键本身）、`en-XA` 伪语言、部分社区翻译按键回退英文、
  语言解析顺序，以及 `logsight.toml` 设置往返
- `tests/search.rs` —— 字面、正则、大小写、仅匹配 ∩ 级别过滤、取消、进度、非法正则
- `tests/levels.rs` —— 所有级别与真实格式的关键字分类、前缀限制、计数/标签
- `tests/hscroll.rs` —— 横向滚动接线：内容宽于视口时出现横向滚动条、`Shift+滚轮` 只滚横向、普通滚轮只滚纵向
- `tests/diff.rs` —— 相同文件、纯新增 / 纯删除、替换（两侧行数相等与不等）、空文件、前后缀裁剪、多处差异、
  哈希敏感性、Myers 编辑上限及降级为 Replace（带/不带已裁剪的前后缀）、行映射
  （`side_by_side_rows`、`row_at`、`change_rows`、`current_change`）、`scan_lines` / `line_bytes`
  （CRLF、无末尾换行、空行）、10 万行仅少量改动与 8 万行完全不同的大输入，以及 300 组确定性随机编辑
  一致性扫描（hunks 能还原两个文件，可视行按顺序恰好各出现一次）
- `detail.rs`（行详情的打开/关闭/切换、超长行全文完整、非法字节 → `U+FFFD`）、`file.rs`（最长行统计）、
  `search.rs`、`highlight.rs`、`render.rs`（内容宽度估算、横向偏移 clamp）、`i18n.rs`（占位符替换、语言匹配、伪语言）、
  `config.rs`（读写设置时保留规则注释）、`fonts.rs`（内置字体含中日韩/西里尔/拉丁字形，
  全角中日韩字形恰好等于两个拉丁字符宽度）中的内联 `#[cfg(test)]` 单元测试

## 新增一门语言

1. 复制 `locales/en.yml` 为 `locales/<tag>.yml`（BCP 47：`de`、`pt-BR`、`zh-TW`……）。
   `_version: 1` 与键名保持不变，只翻译值。
2. 保留英文值里的每个 `{placeholder}` —— 名称相同，位置随意。
   `cargo test --test i18n` 会逐键比较占位符集合。
3. 要么把文件放进 `locales/` 重新编译（会被嵌入），要么把成品放进 `logsight.exe` 旁的 `locales/`
   并在顶栏选择语言。运行时文件按键覆盖内置词条，未提供的回退英文。
4. 运行 `cargo test --test i18n` —— 缺键、多键或占位符不一致都会失败。完整流程见 [CONTRIBUTING.md](CONTRIBUTING.md)。

想找出尚未进入词条的字符串，用 `logsight --lang en-XA` 运行：所有已翻译标签变成 `[!!key!!]`，
仍然可读的英文就是硬编码。

## 已知限制

- **文件关联只登记到「打开方式」，不改默认应用**：写入 `HKCU\Software\Classes` 后，`.log` 的默认处理程序仍是你原来的应用；要让双击直接进 LogSight，需要在系统里手动选一次。资源管理器有时要刷新窗口才显示新的「打开方式」项。拖拽悬停提示依赖平台上报 hover，Windows 的 `WM_DROPFILES` 在落下时直接投递，因此 Windows 上看不到该提示。
- **对比视图只做并排**（没有统一/unified 模式），不做横向滚动（长行在面板边缘裁切），也没有搜索、级别过滤和详情面板。
  它比较的是静态快照：跟随尾部、`--goto`、`--sidebar` 都不适用于它；回到单文件视图的方式只有**单文件视图**
  （打开第一个文件）、`Ctrl+O` 或拖入文件。差异只按 `Delete`/`Insert`/`Replace` 显示，不做行内（字符级）高亮。
- **对比的限制。** 行按 64 位哈希比较，哈希碰撞会把两行不同内容显示为相同（概率 ≈ n²/2⁶⁵）。
  编辑距离超过 2000 或搜索超过 2·10⁸ 次比较时，差异中段显示为一个 `Replace` 块，状态栏提示已降级。
  内存随行数线性增长：偏移表每文件 8 字节/行，比较期间哈希再占 8 字节/行（两个 1 GB / 650 万行日志峰值约
  303 MB 私有提交；超过 10⁹ 行立即降级）——1 GB 文件没问题，真正的边界是本机可用内存。
- **横向滚动范围是估算值。** 索引时记录最长行的字节数（`max_line_len`），等宽字体下按“一字节一格”
  估算内容宽度：UTF-8 中文会被高估，多出来的只是右侧一点空白，不会藏住行尾。行上屏时超过 32 KiB
  的部分不排版（以 `+N bytes` 提示代替），详情面板不受此限制。
- **没有 minimap、没有编辑、不自动换行**（v1 范围之外）。
- 跟随尾部不会自动重跑当前搜索/过滤；状态栏会把结果标记为过期，直到查询或过滤条件变化。
- `bold` 用提亮颜色表现，而不是更粗的字形：内置字体只有 Medium 一档，没有内置 Bold，也就没有第二档字重可切。
- 级别分类只看每行前 160 字节，因此把级别放在超长行末尾的格式会被归为 OTHER。
- 编码识别是启发式：字节恰好是合法 UTF-8 的 GBK 文件会被当作 UTF-8；很短的样本可能有歧义。
  编码下拉可覆盖当前文件的猜测，且不影响索引（除非换行宽度变化）。
- 对 UTF-16/GBK/Big5/Shift_JIS 文件，行内搜索高亮作用于解码后的 UTF-8 文本，而搜索本身扫描原始字节；
  因此中文命中可能被报告在某行，但不会在精确字节偏移处高亮。在旧编码文件里搜索中文，
  只有查询字节与文件字节一致才会命中（UTF-8 查询对 GBK 文件不会命中）。
- 内置字体只有 Noto Sans Mono CJK SC Medium（界面另外优先使用系统比例字体）。阿拉伯/希伯来文字能显示正确字形，但**没有双向重排**
  （egui 从左到右排版）；泰语/天城文可能完全缺字形，回退到 egui 字体或方块。
- 翻译词条规模不大且为手写；`zh-CN` 是目前唯一翻译语言，新增 UI 文案必须同时加入两个文件
  （键对齐测试会强制）。
- 可执行文件三分之二是内嵌中日韩字体，这是“不缺字形”的代价。日志文字从不依赖系统字体；
  界面字体来自系统，读不到时回退内置等宽。
- mmap 的文件会计入进程工作集（见上方内存说明）。
- release 构建使用 `panic = "abort"`；panic 会终止进程而不是展开。
