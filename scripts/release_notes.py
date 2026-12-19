"""Update only the benchmark block on a draft. Published releases are immutable here."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

BEGIN = "<!-- counting-benchmark:start -->"
END = "<!-- counting-benchmark:end -->"


def merge(body, report, tag):
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        raise ValueError("Expected a stable version tag")
    if (
        f"Counting Rust {tag} ·" not in report
        or "### Test configuration" not in report
        or "### Reference tests" not in report
        or "77,472 / 77,472 requests verified" not in report
        or len(re.findall(r"^\| (?:redb|Redis) ·", report, re.M)) != 24
    ):
        raise ValueError("Incomplete or mismatched benchmark")
    block = BEGIN + "\n" + report.strip() + "\n" + END
    if BEGIN not in body and END not in body:
        return body.rstrip() + "\n\n" + block + "\n"
    if (
        body.count(BEGIN) != 1
        or body.count(END) != 1
        or body.index(BEGIN) > body.index(END)
    ):
        raise ValueError("Ambiguous release note markers")
    return body.split(BEGIN)[0] + block + body.split(END)[1]


def verify_assets(directory, tag):
    names = {
        f"counting-rust-{tag}-{system}.tar.gz"
        for system in ("linux-aarch64", "linux-x86_64", "macos-universal")
    }
    expected = set()
    for row in (directory / "SHA256SUMS").read_text().splitlines():
        digest, name = row.split()
        if name not in names or name in expected:
            raise ValueError("Unexpected archive")
        data = (directory / name).read_bytes()
        if not data or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError("Checksum mismatch")
        expected.add(name)
    if expected != names:
        raise ValueError("Missing release archives")


def gh(*args):
    return subprocess.check_output(["gh", *args], text=True)


def main(tag, report):
    publish = os.environ.get("PUBLISH") == "yes"
    title = f"Counting Rust {tag}"
    body = merge(
        f"## {title}\n\n[Release notes](https://github.com/{os.environ['GITHUB_REPOSITORY']}/blob/{tag}/CHANGELOG.md)",
        report,
        tag,
    )
    releases = json.loads(
        gh("api", "--paginate", "--slurp", "repos/{owner}/{repo}/releases?per_page=100")
    )
    existing = [r for page in releases for r in page if r["tag_name"] == tag]
    if len(existing) > 1 or (existing and not existing[0]["draft"]):
        raise ValueError("Expected one draft or an unused release tag")
    with tempfile.TemporaryDirectory() as root:
        directory = Path(root)
        notes = directory / "notes.md"
        if not existing:
            if publish:
                raise ValueError(
                    "Upload the signed-off release assets to a draft first"
                )
            notes.write_text(body)
            gh(
                "release",
                "create",
                tag,
                "--verify-tag",
                "--draft",
                "--title",
                title,
                "--notes-file",
                notes,
            )
            return
        notes.write_text(merge(existing[0]["body"] or "", report, tag))
        flags = []
        if publish:
            gh(
                "release",
                "download",
                tag,
                "--dir",
                directory,
                "--pattern",
                "SHA256SUMS",
                "--pattern",
                "*.tar.gz",
            )
            verify_assets(directory, tag)
            flags = ["--draft=false", "--latest"]
        gh("release", "edit", tag, "--notes-file", notes, *flags)


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]).read_text())
