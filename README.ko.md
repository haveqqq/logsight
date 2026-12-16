<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  1 GB 이상 로그를 위한 빠른 읽기 전용 뷰어 — Rust + egui, 단일 실행 파일.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.en.md">English</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.ja.md">日本語</a> | 한국어 | <a href="README.de.md">Deutsch</a>
</p>

> 커뮤니티 번역: 이 문서는 프로젝트 작성자가 번역했습니다. 원어민의 수정을 환영합니다.

EmEditor 같은 도구에서 "대용량 파일 + 로그 색상" 부분만 가져온 뷰어입니다. 편집기가 아닙니다.

- **mmap으로 열기** — 파일을 메모리로 읽지 않으며 첫 프레임은 약 0.3–0.5초
- **희소 라인 인덱스**를 백그라운드에서 구축하며, 구축 중에도 스크롤 가능
- 보이는 행만 디코딩·강조·레이아웃(galley 캐시로 재배치 없음)
- 레벨 필터(개수 포함), 리터럴/정규식 검색, "일치 행만", tail 추적
- syslog / logback / Python / JSONL 강조 내장, `logsight.toml`로 규칙 추가
- 단일 실행 파일, 런타임 의존성 없음
- **영어 / 중국어 간체 / 중국어 번체 / 한국어 UI** — 즉시 전환, 기본값은 시스템 언어, exe 옆 `locales/`에서 커뮤니티 번역 로드(재빌드 불필요)
- **Noto Sans Mono CJK SC 내장**(OFL 1.1): 라틴, 키릴, 중국어, 일본어, 한국어 로그가 두부 글자 없이 고정폭으로 정렬
- 인코딩 자동 감지와 수동 재정의: UTF-8, UTF-16LE/BE, GBK, Big5, Shift_JIS, Windows-1252. 잘못된 바이트는 `U+FFFD`로 바꾸고 행을 버리지 않음
- **가로 스크롤 + 오른쪽 사이드바** — 행은 줄바꿈하지 않고 행 번호 열은 고정됩니다. `Shift+휠`, `←/→`, `Home/End`로 가로 스크롤하며, 긴 행의 화면 표시 상한은 32 KiB입니다. 행을 클릭하면 오른쪽 사이드바에 **전체 텍스트**(선택·복사 가능, `Esc` 닫기)
- **밀도 맵**(그 사이드바 안) — 파일 전체를 세로 막대 하나로 줄여 ERROR/WARN/INFO가 몰린 위치를 색으로 보여줍니다. 클릭하거나 끌면 해당 행으로 이동하고 현재 보이는 범위는 테두리로 표시됩니다. 아래 레벨 수는 상단 바와 같은 필터로 동작합니다(`Ctrl+]`로 열고 닫기, 가장자리를 끌어 너비 조절)
- **검색 탐색과 줄 이동** — 검색 결과가 있을 때 `F3` / `Shift+F3`로 일치 행을 순환 이동(상태 바에 일치 k / N 표시, 일치 행과 일치 열로 스크롤). `Ctrl+G` 또는 상태 바의 현재 행 클릭으로 줄 이동 입력창을 열고 `Enter`로 확정, `Esc`로 취소

## 스크린샷

release 빌드의 실제 화면(데모 로그: INFO/WARN/ERROR/DEBUG, JSONL, 6 KB 긴 행):

| 메인 화면 | 행 상세 |
|---|---|
| ![영어 메인 화면](docs/screenshots/main-en.png) | ![행 상세 패널](docs/screenshots/detail-en.png) |
| 레벨 색상, 필터 바, 오른쪽 사이드바의 밀도 맵 | 6 KB 행을 클릭하면 사이드바 상세 탭에 전체 텍스트 표시 |

중국어 UI, 추적이 멈췄을 때의 "새 행 N개" 버튼, JSONL 행의 필드 목록: [main-zh.png](docs/screenshots/main-zh.png),
[follow-zh.png](docs/screenshots/follow-zh.png), [detail-json-zh.png](docs/screenshots/detail-json-zh.png).

## 빌드

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

산출물: `target/release/logsight.exe`(약 24 MB, 그중 약 15.1 MB가 내장 폰트).
Rust 1.95+ (edition 2021) 필요. Windows가 주 대상이며 RSS 조회 외에 Windows 전용 로직은 없습니다.

## 실행

```sh
logsight big.log                       # 뷰어 열기
logsight --toml rules.toml big.log     # 추가 강조 규칙
logsight --lang ko big.log             # UI 언어 강제 (auto | en | zh-CN | en-XA)
logsight --follow app.log              # tail 추적 모드로 시작
logsight --bench big.log               # 헤드리스 벤치마크(인덱스/검색/메모리)
logsight --bench-window big.log        # 실제 콜드 스타트 측정 후 종료
logsight --bench-scroll big.log        # 10,000행 스크롤 후 프레임 시간 출력
```

창에 파일을 끌어다 놓거나 **열기**를 사용해도 됩니다.

`logsight.toml`은 exe 옆, 그다음 현재 디렉터리에서 읽습니다(`--toml`로 재정의).

## UI 언어

| | |
|---|---|
| 내장 | 영어(`en`), 중국어 간체(`zh-CN`), 중국어 번체(`zh-TW`), 일본어(`ja`), 한국어(`ko`), 독일어(`de`) |
| 설정 | `logsight.toml`의 `language`, `--lang`, 또는 상단 바 언어 드롭다운(즉시 적용) |
| `auto` | OS UI 언어(`sys-locale`)를 따르고 없으면 `en` |
| 추가 언어 | exe 옆 `locales/`에 `de.yml` 등을 넣으면 키 단위로 덮어쓰고, 빠진 키는 영어로 폴백 |

로그 내용은 절대 번역하지 않습니다. UI만 번역합니다.

번역되지 않은 문자열을 찾으려면 `--lang en-XA`로 실행하세요. 번역된 라벨이 `[!!key!!]`로 바뀌고, 영어로 남는 부분이 하드코딩입니다.

## UI

| 영역 | 내용 |
|------|------|
| 상단 바 | 열기 · 파일명 + 크기 · 검색 · `Aa` · `.*` · 일치 행만 · 추적 · 규칙 다시 읽기 · 사이드바 열기/닫기 · **언어** · **인코딩** |
| 필터 바 | `all` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` 칩(행 수 포함) |
| 본문 | 행 번호(가로 스크롤해도 고정) + 가상 스크롤, 레벨 색상, 타임스탬프, JSON 키/문자열/숫자, ERROR 행 빨간 배경, 하단 가로 스크롤바 |
| 오른쪽 사이드바 · 맵 | 파일 전체의 세로 밀도 막대(ERROR/WARN/INFO 색), 클릭하거나 끌어 이동, 현재 보이는 범위를 테두리로 표시. 아래 레벨 수는 상단 바와 같은 필터. 창 너비 < 900 px이면 처음에 접혀 있고, 열림 상태·탭·너비는 기억됩니다 |
| 오른쪽 사이드바 · 상세 | 행을 클릭하면 전체 텍스트(줄바꿈·선택·복사 가능)와 `복사` / `닫기`. 유효한 JSON 행이면 필드 목록(`key / value`, 중첩은 압축 JSON, 각 필드는 전체 값 복사)도 표시. `Esc` 닫기, 같은 행을 다시 클릭하면 토글 |
| 줄 이동 입력창 | `Ctrl+G` 또는 상태 바의 현재 행 클릭으로 열기. 1..=전체 줄 수를 입력하고 `Enter`로 이동·선택, `Esc`로 취소. 전체 줄 수보다 큰 값은 마지막 줄로 제한되고 0·음수·숫자가 아니면 입력창을 유지하며 안내 표시 |
| 상태 바 | 현재 행(클릭으로 줄 이동) / 보이는 행 · 인코딩(자동/수동) · 인덱스 진행 또는 시간 · 일치 수 + 현재 일치 k / N + 검색 시간 · 워킹셋 / 프라이빗 메모리 |

단축키: `Ctrl+O` 열기 · `Ctrl+F` 검색 · `F3` 다음 일치 · `Shift+F3` 이전 일치 · `Ctrl+G` 줄로 이동 · `Ctrl+R` 규칙 다시 읽기 · `Ctrl+]` 오른쪽 사이드바 열기/닫기 · `Esc` 상세 닫기 / 검색 지우기.
`↑/↓`·`PageUp/PageDown`은 세로, `←/→`·`Home/End`·`Shift+휠`은 가로 스크롤입니다(행 번호 열은 움직이지 않음).

검색 결과가 있으면 `F3` / `Shift+F3`으로 일치 행을 순환하며 앞뒤로 이동하고, 일치 행을 선택해 보이게 스크롤하며 일치 열까지 가로 스크롤합니다(상태 바에 `일치 k / N`). 검색 조건이 바뀌거나 파일이 잘리거나 로테이션되면 일치 위치가 초기화됩니다. 검색어가 없거나 일치가 없거나 스캔 중일 때 `F3`을 누르면 안내만 표시됩니다. `Ctrl+G`(또는 상태 바 현재 행 클릭)로 줄 이동 입력창을 열고 1부터 세는 줄 번호를 `Enter`로 이동·선택합니다. 전체 줄 수보다 큰 값은 마지막 줄로 제한되고, 0·음수·숫자가 아닌 입력은 입력창을 유지하며 범위 안내를 보여줍니다. `Esc`는 입력창만 닫고 검색은 지우지 않습니다.

## 설정

```toml
# logsight.toml — 설정과 강조 규칙을 한 파일에
language = "auto"        # auto | en | zh-CN | zh-TW | ko | locales/ 의 임의 언어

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

지원 키: `name`, `pattern`(정규식), `color`, `bold`, `italic`, `background`, `enabled`.
TOML 손상, 잘못된 색/정규식은 필터 바에 빨간 메시지로 표시되고 내장 규칙은 계속 동작합니다.

## 설계

### 열기와 인덱스(`src/file.rs`)

파일 전체를 `mmap`하고 상주 인덱서 스레드가 `memchr`로 스캔해 인덱스를 추가합니다.

- **인덱스 단위: 64행당 `u64` 하나**(`LINES_PER_BLOCK`). *n*행은 `starts[n/64]`에서 최대 63개 개행을 따라가 찾습니다. 1 GB/650만 행에서 **0.78 MB**(행 단위 인덱스는 52 MB).
- 1 MiB마다 `starts`/`total_lines`/레벨 개수를 같은 뮤텍스로 게시해 이미 인덱싱된 부분은 바로 스크롤 가능.
- 같은 스캔에서 각 행 앞 160바이트로 레벨을 분류하고 칩 개수를 누적.
- **성장**: `set_data`로 새 매핑을 지정하고 미종료 마지막 행을 되돌린 뒤 꼬리를 인덱싱. **잘림/회전**은 인덱스를 초기화.
- 인코딩은 64 KiB 샘플에서 한 번 판별: **BOM** → **NUL 밀도 UTF-16** → **UTF-8 검증**(소량 손상 허용) → **`chardetng`** → **UTF-8 lossy**. 디코딩은 보이는 행 단위(`Cow<str>`).
- **인코딩 드롭다운**으로 재정의 가능. 인덱스는 바이트 오프셋이라 재디코딩 비용이 거의 없고, 개행 폭이 바뀔 때만 인덱스를 재구축.

### 렌더링(`src/render.rs`, `src/main.rs`)

`ScrollArea::show_rows`가 주는 보이는 행만 mmap에서 잘라 디코딩·강조 후 하나의 `LayoutJob`으로 그립니다.

- galley는 512행 FIFO에 `(cache epoch, line)` 키로 캐시. 규칙/파일/결과가 바뀌면 epoch 증가.
- **32 KiB**를 넘는 행은 `… (+N bytes not shown)`와 함께 잘라 한 행이 프레임을 막지 않게 함(상세 패널은 전체 표시).
- 행 번호 열은 본문과 따로 그립니다. 본문 galley는 `x - h_offset`에 놓고 번호는 제자리에 고정하므로
  가로 스크롤이 번호를 끌고 가지 않습니다. 내용 폭은 인덱스가 기록한 가장 긴 행의 바이트 수(`max_line_len`)로
  추정하며 모든 행을 재지 않습니다.
- 행 높이 고정(폰트 행 높이 + 3)이 정확한 가상 스크롤의 기반.

### 검색(`src/search.rs`)

쿼리마다 취소 가능한 스레드:

- `memchr`로 개행 이동(행별 할당 없음)
- 리터럴 대소문자 구분: `memchr::memmem`(SIMD)
- 리터럴 무시: `memchr2` + `eq_ignore_ascii_case`
- 정규식: `regex::bytes` + `case_insensitive`(잘못된 UTF-8도 중단 없음)
- 1 MiB마다 진행률 게시 및 취소 확인
- 같은 스캔에서 레벨 칩용 보이는 행 목록도 만들어 "일치 행만" + 레벨 필터를 한 번에 처리

tail 추적은 `notify`. 변경 시 재매핑하고 이전 오프셋부터 인덱싱을 계속합니다. 추가 시 검색을 자동 재실행하지 않습니다("결과가 오래됨" 표시).

### 국제화(`src/i18n.rs`, `locales/`)

`rust-i18n`이 `locales/*.yml`을 컴파일 시 포함하고(`i18n!("locales")`, `fallback = "en"`), 시작 시 exe 옆 `locales/`를 덮어쓰기로 읽습니다.

- 모든 UI 문자열은 `i18n::tr("key")` / `tr_args`, 키가 식별자
- 자리표시자는 이름 기반(`{count}`, `{path}`), 문자열 연결 없음
- 조회 순서: 런타임 현재 로케일 → 런타임 `en` → 내장 로케일 → 내장 `en`
- 로케일 결정: 설정 → `sys-locale` → `en`(`zh-Hant-TW`는 `zh-TW`로 매칭)
- `--lang en-XA` 의사 로케일은 모든 문자열을 `[!!key!!]`로 바꿔 하드코딩을 찾음

### 폰트(`src/fonts.rs`, `assets/fonts/`)

시작할 때 두 가지 얼굴을 정합니다.

- **로그 텍스트** — Noto Sans Mono CJK SC **Medium**(OFL 1.1, `assets/fonts/LICENSE`)을
  `include_bytes!`로 포함해 고정폭 패밀리 맨 앞에 등록합니다. 반각 라틴/키릴 전진폭은 전각 CJK의
  정확히 절반이라 스크립트가 섞여도 열이 맞습니다. 업스트림이 이 패밀리를 Regular와 Bold로만
  배포하므로, 내장 파일은 가변 폰트의 `wght=500` 인스턴스입니다(Regular보다 한 단계 두꺼울 뿐
  글리프와 메트릭은 동일).
- **UI 텍스트** — 시스템의 비례 CJK 산세리프. Windows는 Microsoft YaHei
  (`C:\Windows\Fonts\msyh.ttc`, face 0) → `msyhl.ttc` → `simhei.ttf`, macOS는 PingFang →
  STHeiti, Linux는 `/usr/share/fonts/...` 아래 `NotoSansCJK-Regular.ttc`를 시도합니다. 컬렉션
  인덱스와 함께 읽으므로 `.ttc`도 동작합니다. **시스템 폰트를 설치하거나 번들하지 않습니다**:
  후보 경로를 모두 읽을 수 없으면 내장 고정폭 폰트로 폴백해 그대로 그립니다.
- 두 패밀리 모두 egui 내장 폰트를 폴백으로 뒤에 둡니다.

글자 크기는 egui 기본값보다 1포인트 큽니다(본문 13 → 14, 작은 글씨 9 → 10, 제목 18 → 19).
로그 행은 14 pt이고, 행 높이는 상수가 아니라 폰트 메트릭에서 나옵니다.

비용: 내장 폰트는 실행 파일의 약 15.1 MB(더 두꺼워져도 크기는 같습니다). 시스템 UI 폰트는
바이너리를 늘리지 않으며, 대신 시스템에 CJK 산세리프가 없는 컴퓨터에서는 UI가 고정폭으로
표시됩니다.

## 성능

개발기: **i7-13700, 64 GB RAM, Windows, NVMe**. 파일: 1,073,741,824바이트, **6,520,152행**.

| 지표 | 목표 | 측정(중앙값) | 결과 |
|---|---|---|---|
| 콜드 스타트 → 첫 상호작용 프레임 | < 1.5 s | **0.115 s** | 통과 |
| 1 GB 전체 인덱스 | < 6 s | **0.44 s** | 통과 |
| 1 GB 리터럴 검색(`ERROR`) | < 3 s | **0.64 s**(990,028건) | 통과 |
| 1 GB 정규식 검색 | 진행률 + 취소 | **0.28 s**(1,392,360건) | 통과 |
| 최대 메모리 | < 400 MB | **프라이빗 커밋 49 MB**(워킹셋은 mmap 포함) | 비고 |
| 10,000행 스크롤 | 눈에 띄는 끊김 없음 | p50 **6.98 ms**, p95 **7.3 ms**, 최대 **13.9 ms** | 통과 |
| release 실행 파일 | ≤ 30 MB | **23.6 MB**(24,758,784바이트, 15.1 MB가 폰트) | 통과 |

메모리 비고: 워킹셋은 mmap 페이지를 포함하므로 1 GB 파일에서 약 1,063 MB로 보이지만 회수 가능한 페이지 캐시입니다. "< 400 MB"에 해당하는 값은 프라이빗 커밋 **약 50 MB**입니다.

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

## 테스트

`cargo test`로 인덱스(CRLF, 마지막 행, 빈 파일, 초장문 행, 64행 블록 경계), 인코딩(UTF-8/UTF-16/GBK/Big5/Shift_JIS/Windows-1252, 잘못된 바이트, 경계에서 잘린 문자), i18n(키/자리표시자 일치, 의사 로케일, 폴백), 검색(리터럴/정규식/대소문자/취소/진행률), 레벨 분류, 가로 스크롤(내용 폭, `Shift+휠`은 가로만, 일반 휠은 세로만),
행 상세(열기/닫기/토글, 초장문 행 전체, 잘못된 바이트 → `U+FFFD`), 가장 긴 행 통계와 내용 폭 추정·오프셋 clamp,
폰트 글리프를 검증합니다.

## 언어 추가

1. `locales/en.yml`을 `locales/<tag>.yml`로 복사(BCP 47: `de`, `pt-BR`, `zh-TW`…). `_version: 1`과 키 이름은 그대로, 값만 번역.
2. 영어 값의 `{placeholder}`를 모두 유지(이름 동일, 위치 자유).
3. `locales/`에 넣고 재빌드하거나 exe 옆 `locales/`에 두고 상단 바에서 선택.
4. `cargo test --test i18n` 실행. 자세한 절차는 [CONTRIBUTING.md](CONTRIBUTING.md).

## 알려진 제한

- **가로 스크롤 범위는 추정값입니다.** 인덱싱 때 가장 긴 행의 바이트 수(`max_line_len`)를 기록하고, 고정폭 글꼴에서
  1바이트 = 1글자 폭으로 너비를 추정합니다. UTF-8 한글/중국어는 과대 추정되지만 오른쪽에 빈 공간이 조금 생길 뿐 행 끝이 가려지지는 않습니다.
  한 행의 32 KiB를 넘는 부분은 레이아웃하지 않고 `+N bytes` 안내로 대체합니다. 상세 패널은 이 제한을 받지 않습니다.
- minimap, 편집, 자동 줄바꿈 없음.
- tail 추적은 검색을 자동 재실행하지 않음(결과 오래됨 표시).
- `bold`는 밝은 색으로 표현(내장 폰트는 Medium뿐이고 굵은 자형은 없음).
- 레벨 판정은 행 앞 160바이트만.
- 인코딩 판별은 휴리스틱. GBK가 우연히 유효한 UTF-8이면 UTF-8로 표시됩니다.
- UTF-16/GBK/Big5/Shift_JIS에서 검색은 원시 바이트, 강조는 디코딩된 UTF-8. CJK 일치가 행 단위로 보고되어도 정확한 바이트 위치에 강조되지 않을 수 있습니다.
- 내장 폰트는 Noto Sans Mono CJK SC뿐. 아랍어/히브리어는 자형은 있으나 **양방향 재정렬 없음**. 태국어/데바나가리는 자형이 없을 수 있습니다.
- 실행 파일의 약 3분의 2가 내장 폰트입니다.
- mmap 파일은 프로세스 워킹셋에 포함됩니다.
- release 빌드는 `panic = "abort"`.
