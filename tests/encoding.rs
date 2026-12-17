//! Encoding detection and per-line decoding: UTF-8, UTF-16LE and GBK.

use std::path::PathBuf;
use std::sync::Mutex;

use logsight::file::{self, Encoding, LineIndex, Source};

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join("logsight-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn load(bytes: &[u8], name: &str) -> (Source, LineIndex, PathBuf) {
    let path = temp_file(name, bytes);
    let src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
    (src, m.into_inner().unwrap(), path)
}

fn all_lines(src: &Source, idx: &LineIndex) -> Vec<String> {
    (0..idx.total_lines)
        .map(|i| file::line_text(&src.data, idx, src.enc, i).unwrap())
        .collect()
}

#[test]
fn utf8_plain_and_multibyte() {
    let text = "2024-05-12 INFO 启动完成\n2024-05-12 ERROR 数据库连接失败\n";
    let (src, idx, path) = load(text.as_bytes(), "u8.log");
    assert_eq!(src.enc, Encoding::Utf8);
    assert_eq!(idx.total_lines, 2);
    assert_eq!(all_lines(&src, &idx)[0], "2024-05-12 INFO 启动完成");
    assert_eq!(all_lines(&src, &idx)[1], "2024-05-12 ERROR 数据库连接失败");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf8_bom_is_stripped() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice("INFO first\n".as_bytes());
    let (src, idx, path) = load(&bytes, "u8bom.log");
    assert_eq!(src.enc, Encoding::Utf8);
    assert_eq!(all_lines(&src, &idx)[0], "INFO first");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf16le_with_bom() {
    let mut bytes = vec![0xFF, 0xFE];
    for u in "2024-05-12T00:00:00Z ERROR 出错了".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    for u in "\r\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    for u in "WARN 下一个".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let (src, idx, path) = load(&bytes, "u16le.log");
    assert_eq!(src.enc, Encoding::Utf16Le);
    assert_eq!(idx.total_lines, 2);
    let lines = all_lines(&src, &idx);
    assert_eq!(lines[0], "2024-05-12T00:00:00Z ERROR 出错了");
    assert_eq!(lines[1], "WARN 下一个");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn utf16be_with_bom() {
    let mut bytes = vec![0xFE, 0xFF];
    for u in "INFO be\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_be_bytes());
    }
    let (src, idx, path) = load(&bytes, "u16be.log");
    assert_eq!(src.enc, Encoding::Utf16Be);
    assert_eq!(idx.total_lines, 1);
    assert_eq!(all_lines(&src, &idx)[0], "INFO be");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn gbk_is_detected_and_decoded() {
    let (gbk_bytes, _, _) = encoding_rs::GBK.encode("2024-05-12 INFO 中文日志 测试");
    let mut bytes = gbk_bytes.to_vec();
    bytes.push(b'\n');
    let (gbk2, _, _) = encoding_rs::GBK.encode("2024-05-12 ERROR 连接失败");
    bytes.extend_from_slice(&gbk2);
    bytes.push(b'\n');

    let (src, idx, path) = load(&bytes, "gbk.log");
    assert_eq!(
        src.enc,
        Encoding::Gbk,
        "invalid UTF-8 sample must fall back to GBK"
    );
    assert_eq!(idx.total_lines, 2);
    let lines = all_lines(&src, &idx);
    assert_eq!(lines[0], "2024-05-12 INFO 中文日志 测试");
    assert_eq!(lines[1], "2024-05-12 ERROR 连接失败");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn ascii_only_is_utf8() {
    assert_eq!(Encoding::detect(b"2024-05-12 INFO hello\n"), Encoding::Utf8);
}

#[test]
fn detection_prefers_bom_over_content() {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend_from_slice(b"I\0N\0F\0O\0");
    assert_eq!(Encoding::detect(&bytes), Encoding::Utf16Le);
}
