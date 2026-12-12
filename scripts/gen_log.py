#!/usr/bin/env python3
"""Generate a synthetic log file for LogSight benchmarks.

Mix of syslog-ish / logback / JSONL lines with realistic field widths so that
1 GB lands around 10 M lines (~100 B per line). Writes in large chunks so a
1 GB file takes a few seconds, not minutes.

Examples:
    python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
    python scripts/gen_log.py --size 20MB --errors 0.02 --out /tmp/small.log
"""

from __future__ import annotations

import argparse
import random
import sys
import time

LEVELS = ["INFO", "INFO", "INFO", "DEBUG", "DEBUG", "WARN", "ERROR", "TRACE"]
SERVICES = [
    "http-nio-8080-exec-3",
    "http-nio-8080-exec-7",
    "main",
    "pool-2-thread-1",
    "kafka-consumer-1",
    "scheduler-4",
]
LOGGERS = [
    "com.example.order.OrderService",
    "com.example.api.GatewayFilter",
    "com.example.db.JdbcTemplate",
    "com.example.auth.TokenValidator",
    "com.example.jobs.NightlyReport",
]
PATHS = ["/api/v1/orders", "/api/v1/users", "/health", "/api/v2/payments"]
REGIONS = ["eu-west-1a", "us-east-1c", "ap-south-1b"]

ERRORS = [
    "java.sql.SQLException: Connection reset by peer",
    'cause: java.net.SocketTimeoutException: Read timed out after 30000ms',
    "org.springframework.dao.DeadlockLoserDataAccessException: deadlock detected",
    "javax.crypto.BadPaddingException: Given final block not properly padded",
]


def parse_size(text: str) -> int:
    t = text.strip().upper()
    mult = 1
    for suffix, m in (
        ("TB", 1024**4),
        ("GB", 1024**3),
        ("MB", 1024**2),
        ("KB", 1024),
        ("B", 1),
    ):
        if t.endswith(suffix):
            t = t[: -len(suffix)]
            mult = m
            break
    return int(float(t) * mult)


def build_chunk(start: int, count: int, rng: random.Random, err_ratio: float, long_every: int) -> str:
    out: list[str] = []
    add = out.append
    for i in range(start, start + count):
        ms = i % 1000
        ts = f"2024-05-12T{(i // 3600) % 24:02d}:{(i // 60) % 60:02d}:{i % 60:02d}.{ms:03d}Z"
        if rng.random() < err_ratio:
            lvl = "ERROR" if rng.random() < 0.7 else "WARN"
            err = rng.choice(ERRORS)
            add(
                f'{ts} {lvl:<5} [{rng.choice(SERVICES)}] {rng.choice(LOGGERS)} : '
                f'orderId=ORD-{i:09d} region={rng.choice(REGIONS)} '
                f'status=failed msg="{err}" retry={rng.randint(1, 5)}'
            )
            if rng.random() < 0.25:
                add(f'\tat com.example.order.OrderService.submit(OrderService.java:{rng.randint(80, 400)})')
        elif rng.random() < 0.30:
            # JSONL
            add(
                f'{{"time":"{ts}","level":"{rng.choice(LEVELS).lower()}","service":"checkout",'
                f'"trace_id":"{rng.getrandbits(64):016x}","orderId":"ORD-{i:09d}",'
                f'"path":"{rng.choice(PATHS)}","status":{rng.choice([200, 200, 201, 404, 500])},'
                f'"duration_ms":{rng.randint(1, 900)},"cache_hit":{str(rng.random() < 0.6).lower()}}}'
            )
        else:
            lvl = rng.choice(LEVELS)
            add(
                f"{ts} {lvl:<5} [{rng.choice(SERVICES)}] {rng.choice(LOGGERS)} : "
                f"handled request path={rng.choice(PATHS)} "
                f"status={rng.choice([200, 200, 201, 304, 500])} "
                f"dur={rng.randint(1, 900)}ms bytes={rng.randint(120, 9000)}"
            )
        if long_every and i % long_every == 0:
            payload = "A" * 12000
            add(f"{ts} INFO  [payload] uploading blob={payload} done")
    return "\n".join(out) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--size", default="1GB", help="target size, e.g. 1GB / 200MB")
    ap.add_argument("--out", required=True, help="output path")
    ap.add_argument("--errors", type=float, default=0.05, help="fraction of error/warn lines")
    ap.add_argument("--long-every", type=int, default=20000, help="add a 12 KB line every N lines (0=off)")
    ap.add_argument("--seed", type=int, default=42)
    args = ap.parse_args()

    target = parse_size(args.size)
    rng = random.Random(args.seed)
    written = 0
    line_no = 0
    chunk_lines = 20_000
    t0 = time.time()
    with open(args.out, "wb") as f:
        while written < target:
            # shrink the last chunks so the file lands on the requested size
            n = max(1, min(chunk_lines, (target - written) // 60 + 1))
            chunk = build_chunk(line_no, n, rng, args.errors, args.long_every)
            data = chunk.encode("utf-8")
            if written + len(data) > target:
                data = data[: target - written]
            f.write(data)
            written += len(data)
            line_no += n
            if written and (written // (64 * 1024 * 1024)) != ((written - len(data)) // (64 * 1024 * 1024)):
                pct = 100.0 * written / target
                sys.stderr.write(f"\r{pct:5.1f}%  {written / 1024**3:.2f} GiB  {line_no:,} lines")
                sys.stderr.flush()
    dt = time.time() - t0
    sys.stderr.write(f"\rwrote {written:,} bytes ({written / 1024**3:.2f} GiB), ~{line_no:,} lines in {dt:.1f}s\n")
    print(args.out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
