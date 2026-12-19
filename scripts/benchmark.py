"""Isolated HTTP release benchmark. Only aggregate results leave the process."""

import subprocess as sp
import contextlib
import tempfile
import time
import socket
import json
import sys
import os
import platform
import re
from pathlib import Path
from benchmark_table import MODES, LOADS, render

if not __debug__:
    raise RuntimeError("Benchmarks require assertion checks")


def run(*args, **kw):
    return sp.check_output(args, **kw).decode()


@contextlib.contextmanager
def process(args, **kw):
    p = sp.Popen(args, stdout=sp.DEVNULL, **kw)
    try:
        yield p
    finally:
        if p.poll() is None:
            p.terminate()
            try:
                p.wait(timeout=15)
            except sp.TimeoutExpired:
                p.kill()
                p.wait()
                raise


def ready(p, addr):
    for i in range(500):
        assert p.poll() is None
        try:
            if isinstance(addr, str):
                with socket.socket(socket.AF_UNIX) as s:
                    s.connect(addr)
            else:
                socket.create_connection(addr).close()
            return
        except OSError:
            time.sleep(0.02)
    raise Exception("timeout")


def hardware(pid):
    # Publish counts only. No CPU model, hostname, IP, device ID or raw logs.
    count = len(os.sched_getaffinity(pid)) if hasattr(os, "sched_getaffinity") else os.cpu_count()
    nodes = len(list(Path("/sys/devices/system/node").glob("node[0-9]*")))
    ram = None
    if hasattr(os, "sysconf"):
        try:
            ram = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
        except (ValueError, OSError):
            pass
    return count, nodes or None, round(ram / (1 << 30), 1) if ram and ram > 0 else None


def configuration(samples):
    rows = ["### Test configuration", "",
            "| Backend | Allowed logical CPUs | Visible NUMA nodes | Host RAM GiB | HTTP workers | Shard workers | Cache ceiling MiB | Early checkpoint MiB |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for name in ("Standalone", "Redis"):
        subset = [s[1:] for s in samples if s[0] == name]
        if not subset:
            raise ValueError("Missing configuration")
        def span(col):
            values = sorted(set(v for v in col if v is not None))
            if not values:
                return "—"
            return str(values[0]) if len(values) == 1 else f"{values[0]}–{values[-1]}"
        rows.append("| " + name + " | " + " | ".join(map(span, zip(*subset))) + " |")
    rows.extend(["", "One service process per trial. Host RAM is OS-visible memory, not a container guarantee. "
                 "Thread counts and memory limits are startup values. Standalone may tune HTTP and shard pools during the run. "
                 "Strict commits bypass the checkpoint threshold. Ranges cover the observed trials."])
    return "\n".join(rows)


def read_settings(text):
    workers = re.search(r"^Counting HTTP workers=(\d+)$", text, re.M)
    limits = re.search(r"^Counting redb cache_mib=(\d+) batch_mib=(\d+) instances=1$", text, re.M)
    shards = re.search(r"^Counting redb shard_workers=(\d+)$", text, re.M)
    if not workers or not limits or not shards:
        raise ValueError("Missing Standalone settings")
    return int(workers[1]), int(shards[1]), int(limits[1]), int(limits[2])


def measure(mode, trial, exe, verify, configs):
    with tempfile.TemporaryDirectory(dir="/tmp") as d, contextlib.ExitStack() as stack:
        red = mode in ("redb", "strict")
        sock = d + "/redis.sock"
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        env = dict(
            PORT=str(port),
            COUNTING_DATA=d,
            COUNTING_ORIGIN="https://stats.example.org",
            PATH="",
        )
        if mode == "strict":
            env["COUNTING_REDB_SYNC"] = "always"

        def redis():
            p = stack.enter_context(
                process(
                    [
                        "redis-server",
                        "--dir",
                        d,
                        "--port",
                        "0",
                        "--unixsocket",
                        sock,
                        "--unixsocketperm",
                        "700",
                        "--appendonly",
                        "yes",
                        "--appendfsync",
                        mode,
                        "--save",
                        "",
                        "--auto-aof-rewrite-percentage",
                        "0",
                        "--maxmemory-policy",
                        "noeviction",
                    ]
                )
            )
            ready(p, sock)
            for _ in range(500):
                if cli("PING").strip() == "PONG":
                    break
                time.sleep(0.02)
            assert cli("CONFIG", "GET", "appendfsync").splitlines()[-1] == mode
            return p

        def cli(*args):
            return run("redis-cli", "-s", sock, "--raw", *args)

        if not red:
            rp = redis()
            run(exe, "init", env=env)
        ids = {}
        results = []
        startup = stack.enter_context(tempfile.TemporaryFile(mode="w+"))
        with process([exe] + (["standalone"] if red else []), env=env, stderr=startup) as p:
            ready(p, ("127.0.0.1", port))
            if mode == "redb":
                startup.seek(0)
                configs.append(("Standalone", *hardware(p.pid), *read_settings(startup.read())))
            elif mode == "everysec":
                configs.append(("Redis", *hardware(p.pid), 2, None, None, None))
            for c, n in LOADS.items():
                for route in ["home", "image"] if trial % 2 else ["image", "home"]:
                    w = max(50, c * 4)
                    out = json.loads(
                        run(
                            "node",
                            Path(__file__).resolve().parents[1] / "test/benchmark.mjs",
                            str(port),
                            str(c),
                            str(n),
                            str(w),
                            route,
                        )
                    )
                    assert len(out["rows"]) == w + n
                    for rid, *rest in out["rows"]:
                        assert rid not in ids
                        ids[rid] = out["path"]
                    r = dict(
                        mode=mode,
                        trial=trial,
                        c=c,
                        n=n,
                        w=w,
                        route=route,
                        ms=out["ms"],
                        samples=[x[1:] for x in out["rows"][w:]],
                    )
                    results.append(r)
                    print(mode, trial, c, route, round(n * 1000 / r["ms"]), flush=True)
        assert p.returncode == 0
        if red:
            assert not (Path(d) / "counting.flushing").exists()
            assert (Path(d) / "counting.wal").stat().st_size == 0
            lines = run(verify, d + "/counting.redb").splitlines()
        else:
            rp.terminate()
            assert rp.wait(timeout=10) == 0
            redis()
            raw = cli("XRANGE", "count:r1:requests", "-", "+").splitlines()
            print(
                "stream rows",
                len(raw),
                "xlen",
                cli("XLEN", "count:r1:requests").strip(),
                flush=True,
            )
            assert len(raw) == 3 * len(ids)
            lines = raw[2::3]
            assert [
                int(x)
                for x in cli("HMGET", "count:r1:counts", "@", "benchmark").splitlines()
            ] == [len(ids) // 2] * 2
        got = {}
        for line in lines:
            v = json.loads(line)
            assert v["method"] == "GET" and v["status"] == 200
            got[v["request_id"]] = v["path"]
        assert len(lines) == len(ids) == 6456 and got == ids, (
            len(lines),
            len(got),
            len(ids),
        )
        print("VERIFIED", mode, trial, len(ids), flush=True)
        return results


def benchmark(exe, verify):
    version = run(exe, "--version").strip().split()[-1]
    if not re.fullmatch(r"[0-9]+[.][0-9]+[.][0-9]+", version):
        raise ValueError("Expected a stable release version")
    redis = re.search(r"v=([0-9.]+)", run("redis-server", "--version"))[1]
    node = run("node", "--version").strip()
    environment = f"Counting Rust v{version} · {platform.system()} {platform.machine()} · Redis {redis} (Unix socket) · Node.js {node} load generator"
    configs = []
    modes = list(MODES)
    results = []
    for i in range(3):
        for mode in modes[i:] + modes[:i]:
            results.extend(measure(mode, i + 1, exe, verify, configs))
    reference = Path(__file__).resolve().parents[1] / "docs/SCALING.md"
    return render(results, environment + "\n\n" + configuration(configs)) + "\n" + reference.read_text()


if __name__ == "__main__":
    exe, verify, output = map(Path, sys.argv[1:])
    if output.resolve() in {exe.resolve(), verify.resolve()}:
        raise ValueError("Invalid report path")
    output.unlink(missing_ok=True)
    report = benchmark(exe.resolve(), verify.resolve())
    output.write_text(report, encoding="utf-8")
