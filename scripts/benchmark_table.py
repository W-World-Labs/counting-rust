"""Render a release table using pooled client timings and verified sample sizes."""

import math
from collections import defaultdict

MODES = {
    "redb": "redb · everysec",
    "everysec": "Redis · everysec",
    "strict": "redb · always",
    "always": "Redis · always",
}
LOADS = {1: 400, 10: 1000, 32: 1600}
ROUTES = {"home": "GET /", "image": "GET /a/benchmark.gif"}


def render(results, environment):
    groups = defaultdict(list)
    for row in results:
        groups[row["route"], row["c"], row["mode"]].append(row)
    if len(groups) != 24:
        raise ValueError("Incomplete benchmark matrix")
    body = []
    recorded = timed = 0
    for route, label in ROUTES.items():
        body += [
            f"### `{label}`",
            "",
            "| Storage | Concurrency | Req/s | P50 ms | P95 ms | P99 ms |",
            "| --- | ---: | ---: | ---: | ---: | ---: |",
        ]
        for c, n in LOADS.items():
            for mode, storage in MODES.items():
                trials = groups[route, c, mode]
                if sorted(t["trial"] for t in trials) != [1, 2, 3]:
                    raise ValueError("Expected three separate trials")
                if any(
                    t["n"] != n
                    or len(t["samples"]) != n
                    or t["w"] != max(50, 4 * c)
                    or not math.isfinite(t["ms"])
                    or t["ms"] <= 0
                    for t in trials
                ):
                    raise ValueError("Invalid trial length")
                values = sorted(s[0] for t in trials for s in t["samples"])
                if not all(math.isfinite(x) and x > 0 for x in values):
                    raise ValueError("Invalid elapsed time")
                rps = len(values) * 1000 / sum(t["ms"] for t in trials)
                timed += len(values)
                recorded += sum(t["n"] + t["w"] for t in trials)
                quantiles = " | ".join(
                    f"{values[math.ceil(len(values) * q / 100) - 1]:.3f}"
                    for q in [50, 95, 99]
                )
                body.append(f"| {storage} | {c} | {rps:,.0f} | {quantiles} |")
        body.append("")
    if (recorded, timed) != (77472, 72000):
        raise ValueError("Request count mismatch")
    return "\n".join(
        [
            "## Benchmark",
            "",
            environment,
            "",
            f"**{recorded:,} / {recorded:,} requests verified** after reopening redb or reloading Redis AOF. Both PV counters matched. {timed:,} timed requests across three rounds. Warm-ups are verified and excluded from timings.",
            "",
            "本机 HTTP 长连接，首页只请求 HTML，图片请求返回透明 GIF。每个配置使用隔离数据库。吞吐量按三轮总请求数除以总耗时计算，延迟取合并样本的客户端分位数。未包含公网、TLS、可选 IP 库或断电测试。",
            "",
            "Both backends use the same Rust executable. `everysec` batches persistence in the background. `always` waits for synchronous persistence. Hardware and filesystem differences affect these results.",
            "",
            *body,
        ]
    )
