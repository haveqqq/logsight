# LogSight

A fast, read-only log viewer for very large files (1 GB+), built with Rust + egui.

- mmap-based open; lines indexed in the background
- only visible rows are decoded, highlighted and laid out
- built-in log highlighting (timestamp, level, JSON keys/strings/numbers)
- level filters, literal/regex search, follow-tail
- single executable, no runtime dependency

Status: v1 in progress.
