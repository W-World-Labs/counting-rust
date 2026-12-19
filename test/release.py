"""Offline checks for draft updates and the release gate."""

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from benchmark_table import MODES, LOADS, ROUTES, render
from release_notes import merge, verify_assets


class ReleaseChecks(unittest.TestCase):
    def test_matrix(self):
        trials = [
            dict(
                mode=mode,
                route=route,
                trial=i,
                c=c,
                n=n,
                w=max(50, 4 * c),
                ms=n,
                samples=[[1.0]] * n,
            )
            for mode in MODES
            for route in ROUTES
            for c, n in LOADS.items()
            for i in range(1, 4)
        ]
        report = render(trials, "Counting Rust v2.1.0 · test")
        base = "Original release notes"
        merged = merge(base, report, "v2.1.0")
        self.assertEqual(merge(merged, report, "v2.1.0"), merged)
        self.assertTrue(merged.startswith(base))
        with self.assertRaises(ValueError):
            merge(base, report, "v2.1.1")
        with self.assertRaises(ValueError):
            render(trials[:-1], "test")
        trials[-1]["samples"] = []
        with self.assertRaises(ValueError):
            render(trials, "test")

    def test_assets(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            sums = []
            for system in ("linux-aarch64", "linux-x86_64", "macos-universal"):
                archive = root / f"counting-rust-v2.1.0-{system}.tar.gz"
                archive.write_bytes(system.encode())
                sums.append(
                    hashlib.sha256(archive.read_bytes()).hexdigest()
                    + "  "
                    + archive.name
                )
            (root / "SHA256SUMS").write_text("\n".join(sums))
            verify_assets(root, "v2.1.0")
            archive.write_bytes(b"modified")
            with self.assertRaises(ValueError):
                verify_assets(root, "v2.1.0")


if __name__ == "__main__":
    unittest.main()
