//! Encoding fixtures: detection order, per-encoding decoding, and the promise
//! that bad bytes become U+FFFD instead of a panic or a dropped line.
//!
//! Every fixture is generated inline, so the tests do not depend on binary
//! files in the repo (and the bytes stay reviewable).

use std::path::PathBuf;
use std::sync::Mutex;

use logsight::file::{self, Encoding, LineIndex, Source, SAMPLE_BYTES};

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join("logsight-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn open(bytes: &[u8], name: &str) -> (Source, LineIndex, PathBuf) {
    let path = temp_file(name, bytes);
    let src = Source::open(&path).unwrap();
    let index = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &index, &|| false);
    (src, index.into_inner().unwrap(), path)
}

fn lines(src: &Source, idx: &LineIndex) -> Vec<String> {
    (0..idx.total_lines)
        .map(|i| file::line_text(&src.data, idx, src.enc, i).unwrap())
        .collect()
}

fn utf16(text: &str, big_endian: bool, bom: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if bom {
        out.extend_from_slice(if big_endian {
            &[0xFE, 0xFF]
        } else {
            &[0xFF, 0xFE]
        });
    }
    for unit in text.encode_utf16() {
        out.extend_from_slice(&if big_endian {
            unit.to_be_bytes()
        } else {
            unit.to_le_bytes()
        });
    }
    out
}

const CJK_LOG: &str =
    "2024-05-12 INFO 启动完成，服务开始监听\n2024-05-12 ERROR 数据库连接失败：连接被重置\n";

// ------------------------------------------------------------------ UTF-8

#[test]
fn utf8_without_bom() {
    let (src, idx, path) = open(CJK_LOG.as_bytes(), "fx-u8.log");
    assert_eq!(src.enc, Encoding::Utf8);
    let got = lines(&src, &idx);
    assert_eq!(got[0], "2024-05-12 INFO 启动完成，服务开始监听");
    assert!(!got[1].contains('\u{FFFD}'));
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf8_with_bom() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(CJK_LOG.as_bytes());
    let (src, idx, path) = open(&bytes, "fx-u8bom.log");
    assert_eq!(src.enc, Encoding::Utf8);
    assert_eq!(
        lines(&src, &idx)[0],
        "2024-05-12 INFO 启动完成，服务开始监听"
    );
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf8_sample_cut_inside_a_character_is_still_utf8() {
    // A 64 KiB sample almost always ends mid-character; that must not be read
    // as evidence of a legacy code page.
    let mut bytes = Vec::new();
    while bytes.len() + 3 < SAMPLE_BYTES {
        bytes.extend_from_slice("中".as_bytes());
    }
    assert_eq!(Encoding::detect(&bytes), Encoding::Utf8);
}

// ----------------------------------------------------------------- UTF-16

#[test]
fn utf16le_with_bom() {
    let bytes = utf16(CJK_LOG, false, true);
    let (src, idx, path) = open(&bytes, "fx-u16le.log");
    assert_eq!(src.enc, Encoding::Utf16Le);
    assert_eq!(lines(&src, &idx).len(), 2);
    assert_eq!(
        lines(&src, &idx)[1],
        "2024-05-12 ERROR 数据库连接失败：连接被重置"
    );
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf16be_with_bom() {
    let bytes = utf16(CJK_LOG, true, true);
    let (src, idx, path) = open(&bytes, "fx-u16be.log");
    assert_eq!(src.enc, Encoding::Utf16Be);
    assert_eq!(
        lines(&src, &idx)[0],
        "2024-05-12 INFO 启动完成，服务开始监听"
    );
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf16_without_bom_is_recognised_from_nul_density() {
    // BOM-less UTF-16 ASCII is byte-valid UTF-8 full of NULs, so the NUL check
    // has to win over the UTF-8 check.
    let ascii = "2024-05-12T00:00:01Z INFO service started on port 8080\n2024-05-12T00:00:02Z WARN slow request 1200 ms\n";
    let le = utf16(ascii, false, false);
    assert_eq!(Encoding::detect(&le), Encoding::Utf16Le, "LE sample");
    let (src, idx, path) = open(&le, "fx-u16le-nobom.log");
    assert_eq!(src.enc, Encoding::Utf16Le);
    assert_eq!(idx.total_lines, 2);
    assert!(lines(&src, &idx)[0].starts_with("2024-05-12T00:00:01Z INFO"));
    drop(src);
    let _ = std::fs::remove_file(path);

    let be = utf16(ascii, true, false);
    assert_eq!(Encoding::detect(&be), Encoding::Utf16Be, "BE sample");
    let (src, idx, path) = open(&be, "fx-u16be-nobom.log");
    assert_eq!(src.enc, Encoding::Utf16Be);
    assert_eq!(idx.total_lines, 2);
    assert!(lines(&src, &idx)[1].contains("WARN"));
    drop(src);
    let _ = std::fs::remove_file(path);
}

// ------------------------------------------------- legacy CJK and Latin-1

fn sample_lines(lines: &[&str], enc: &'static encoding_rs::Encoding) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        let (bytes, _, had_errors) = enc.encode(line);
        assert!(!had_errors, "{:?} cannot encode {line:?}", enc.name());
        out.extend_from_slice(&bytes);
        out.push(b'\n');
    }
    out
}

const GBK_LINES: [&str; 4] = [
    "2024-05-12 08:00:01 INFO 订单服务启动完成，监听端口 8080",
    "2024-05-12 08:00:02 WARN 数据库连接池使用率达到 85%，请检查慢查询",
    "2024-05-12 08:00:03 ERROR 支付回调验签失败，订单号 202405120001",
    "2024-05-12 08:00:04 INFO 定时任务清理过期会话完成，共清理 128 条记录",
];

#[test]
fn gbk_is_detected_and_decoded() {
    let bytes = sample_lines(&GBK_LINES, encoding_rs::GBK);
    let (src, idx, path) = open(&bytes, "fx-gbk.log");
    assert_eq!(src.enc, Encoding::Gbk, "detection");
    let got = lines(&src, &idx);
    assert_eq!(got.len(), GBK_LINES.len());
    assert_eq!(got[0], GBK_LINES[0]);
    assert_eq!(got[2], GBK_LINES[2]);
    assert!(!got[3].contains('\u{FFFD}'));
    drop(src);
    let _ = std::fs::remove_file(path);
}

const BIG5_LINES: [&str; 4] = [
    "2024-05-12 08:00:01 INFO 訂單服務啟動完成，監聽連接埠 8080",
    "2024-05-12 08:00:02 WARN 資料庫連線池使用率達到百分之八十五",
    "2024-05-12 08:00:03 ERROR 付款回呼驗證失敗，訂單編號 202405120001",
    "2024-05-12 08:00:04 INFO 排程工作清理過期工作階段完成",
];

#[test]
fn big5_is_detected_and_decoded() {
    let bytes = sample_lines(&BIG5_LINES, encoding_rs::BIG5);
    let (src, idx, path) = open(&bytes, "fx-big5.log");
    assert_eq!(src.enc, Encoding::Big5, "detection");
    let got = lines(&src, &idx);
    assert_eq!(got[0], BIG5_LINES[0]);
    assert_eq!(got[2], BIG5_LINES[2]);
    drop(src);
    let _ = std::fs::remove_file(path);
}

const SJIS_LINES: [&str; 4] = [
    "2024-05-12 08:00:01 INFO 注文サービスを起動しました。ポート 8080 で待機中",
    "2024-05-12 08:00:02 WARN データベース接続プールの使用率が 85% に達しました",
    "2024-05-12 08:00:03 ERROR 決済コールバックの署名検証に失敗しました",
    "2024-05-12 08:00:04 INFO 期限切れセッションのクリーンアップが完了しました",
];

#[test]
fn shift_jis_is_detected_and_decoded() {
    let bytes = sample_lines(&SJIS_LINES, encoding_rs::SHIFT_JIS);
    let (src, idx, path) = open(&bytes, "fx-sjis.log");
    assert_eq!(src.enc, Encoding::ShiftJis, "detection");
    let got = lines(&src, &idx);
    assert_eq!(got[0], SJIS_LINES[0]);
    assert_eq!(got[2], SJIS_LINES[2]);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn windows_1252_decodes_accents_and_quotes() {
    let bytes = b"2024-05-12 INFO caf\xe9 \x93delivered\x94 100%\n";
    assert_eq!(
        Encoding::Windows1252.decode(&bytes[16..22]),
        "café \u{201c}"
    );
    let got = Encoding::Windows1252.decode(&bytes[..bytes.len() - 1]);
    assert_eq!(got, "2024-05-12 INFO café \u{201c}delivered\u{201d} 100%");
}

// ------------------------------------------------------ hostile / broken

#[test]
fn invalid_bytes_become_replacement_characters() {
    // A UTF-8 log with a few corrupt bytes: the file must stay UTF-8 (one bad
    // byte may not turn the whole viewer into mojibake) and the bad bytes must
    // become U+FFFD without dropping the line.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(CJK_LOG.as_bytes());
    bytes.extend_from_slice(
        b"2024-05-12 WARN \xff\xfe \x80\x80 damaged record \xe4\xb8 aded tail\n",
    );
    bytes.extend_from_slice(CJK_LOG.as_bytes());
    let (src, idx, path) = open(&bytes, "fx-invalid.log");
    assert_eq!(src.enc, Encoding::Utf8, "a mostly-UTF-8 sample stays UTF-8");
    let got = lines(&src, &idx);
    assert_eq!(got.len(), 5, "no line may be dropped");
    assert!(!got[0].contains('\u{FFFD}'));
    assert!(got[2].contains('\u{FFFD}'), "got {:?}", got[2]);
    assert_eq!(got[4], "2024-05-12 ERROR 数据库连接失败：连接被重置");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn forced_utf8_survives_broken_bytes() {
    // Whatever detection decides, an explicit UTF-8 override must decode any
    // byte soup into replacement characters and keep every line.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"INFO before\n");
    bytes.extend_from_slice(b"INFO \xff\xfe invalid \x80\x80 bytes\n");
    bytes.extend_from_slice(b"INFO cute\n");
    let (mut src, idx, path) = open(&bytes, "fx-invalid-forced.log");
    src.enc = Encoding::Utf8;
    let got = lines(&src, &idx);
    assert_eq!(got.len(), 3, "no line may be dropped");
    assert_eq!(got[0], "INFO before");
    assert!(got[1].contains('\u{FFFD}'), "got {:?}", got[1]);
    assert_eq!(got[2], "INFO cute");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn multi_byte_character_cut_at_the_line_boundary() {
    // "中" is E4 B8 AD; the line ends after E4 B8, i.e. one byte short.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"INFO first\n");
    bytes.extend_from_slice(b"WARN \xe4\xb8\n");
    bytes.extend_from_slice(b"INFO last\n");
    let (src, idx, path) = open(&bytes, "fx-cut.log");
    let got = lines(&src, &idx);
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], "INFO first");
    assert!(got[1].contains('\u{FFFD}'), "got {:?}", got[1]);
    assert_eq!(got[2], "INFO last");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn no_encoding_panics_on_arbitrary_bytes() {
    let mut bytes: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
    bytes.truncate(4093); // end inside a sequence for the multi-byte encodings
    for enc in Encoding::CHOICES {
        let text = enc.decode(&bytes);
        assert!(!text.is_empty(), "{} decoded to nothing", enc.name());
    }
    assert_eq!(Encoding::ShiftJis.decode(b""), "");
}

// -------------------------------------------------------- mixed language

#[test]
fn mixed_language_utf8_file_decodes() {
    let text = "INFO 中文日志 / Русский текст / نص عربي / English — 混排\n";
    let (src, idx, path) = open(text.as_bytes(), "fx-mixed.log");
    assert_eq!(src.enc, Encoding::Utf8);
    let got = lines(&src, &idx);
    assert_eq!(got[0], text.trim_end());
    assert!(!got[0].contains('\u{FFFD}'));
    drop(src);
    let _ = std::fs::remove_file(path);
}

// ------------------------------------------------------ manual override

#[test]
fn manual_override_redecodes_without_touching_the_index() {
    let bytes = sample_lines(&GBK_LINES, encoding_rs::GBK);
    let (mut src, idx, path) = open(&bytes, "fx-override.log");
    assert_eq!(src.enc, Encoding::Gbk);
    let before = lines(&src, &idx);
    let indexed_lines = idx.total_lines;

    // Force UTF-8 on GBK bytes: visible text degrades to replacement chars,
    // but the byte index (and therefore the line count) stays valid.
    src.enc = Encoding::Utf8;
    let lossy = lines(&src, &idx);
    assert_eq!(idx.total_lines, indexed_lines);
    assert!(lossy[0].contains('\u{FFFD}'));
    assert_ne!(lossy[0], before[0]);

    // Back to auto's answer: the original text returns.
    src.enc = src.detected;
    assert_eq!(lines(&src, &idx)[0], before[0]);

    // Switching to a two-byte newline encoding invalidates the old byte index;
    // reads must fail safely (the app rebuilds the index in this case) rather
    // than return garbage or panic.
    let two_byte = Encoding::Utf16Le;
    assert_eq!(two_byte.nl_width(), 2);
    src.enc = two_byte;
    let _ = file::line_range(&src.data, &idx, two_byte, 0); // must not panic
    let rebuilt = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, two_byte, &rebuilt, &|| false);
    let rebuilt = rebuilt.into_inner().unwrap();
    assert_ne!(rebuilt.total_lines, indexed_lines);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn detection_never_returns_utf16_for_plain_ascii() {
    assert_eq!(
        Encoding::detect(b"2024-05-12 INFO hello world\n"),
        Encoding::Utf8
    );
    assert_eq!(Encoding::detect(b""), Encoding::Utf8);
    // a short ASCII sample must not trigger the NUL heuristic
    assert_eq!(Encoding::detect(b"hi"), Encoding::Utf8);
}
