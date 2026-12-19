"""Run a disposable Counting demo on loopback. Requires only Python 3."""
import argparse
from http.client import HTTPConnection
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def demo(binary, check):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    origin = f"http://127.0.0.1:{port}"

    def request(path, source=None):
        conn = HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            headers = {"Referer": f"https://{source}/article"} if source else {}
            conn.request("GET", path, headers=headers)
            response = conn.getresponse()
            body = response.read()
            if response.status != 200 or not response.getheader("X-Counting-Id"):
                raise RuntimeError(f"{path} returned {response.status} or no request ID")
            return body
        finally:
            conn.close()

    with tempfile.TemporaryDirectory(prefix="counting-demo-") as root:
        # Do not inherit a production data directory, proxy settings or secrets.
        proc = subprocess.Popen([str(binary.resolve(strict=True)), "standalone"],
                                cwd=root, env={"PORT": str(port)})
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError("Counting exited during startup")
                try:
                    request("/")
                    break
                except ConnectionRefusedError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("Counting did not start")

            hits = [("docs", "example.org")] * 5 + [("blog", "example.com")] * 3
            for point, source in hits:
                if not request(f"/a/demo/{point}.gif", source).startswith(b"GIF"):
                    raise RuntimeError("Expected a GIF response")
            for query, expected in [("", 8), ("?point=docs", 5), ("?point=blog", 3),
                                    ("?source=example.org", 5), ("?source=example.com", 3)]:
                count = json.loads(request("/api/data/r/demo" + query))["count"]
                if count != expected:
                    raise RuntimeError(f"{query} expected {expected}, got {count}")
            request("/r/demo")
            print(f"8 views · docs 5 · blog 3 · {origin}/r/demo", flush=True)
            if not check:
                print("Press Ctrl+C to stop and remove the demo data.", flush=True)
                proc.wait()
        except KeyboardInterrupt:
            if check:
                raise
        finally:
            if proc.poll() is None:
                proc.terminate()
            try:
                proc.wait(timeout=15)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
                raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to the Counting Rust executable")
    parser.add_argument("--check", action="store_true", help="Verify counts and exit")
    args = parser.parse_args()
    demo(args.binary, args.check)
