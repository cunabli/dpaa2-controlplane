#!/usr/bin/env python3
"""Fail the ladder when a committed ITF trace no longer equals a fresh freeze.

Bead dpaa2-controlplane-dla.1 (ruling R-QLM-16). Re-runs every
`model:freeze*` script in package.json with its `models/traces/` output paths
rewritten into a temp dir, then compares each fresh trace with the committed
one by JSON deep equality on `vars` and `states`. The volatile `#meta` (top
level and per state) is ignored, the same fields scripts/hooks/mask-itf.mjs
masks for git. Prints each stale trace with its first differing JSON path, each
committed trace no command produces, and each produced trace not committed;
exits 1 on any of them.
"""

import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]  # models/helpers/ -> repo root
TRACES = "models/traces/"


def first_diff(a, b, path="$"):
    """The first JSON path where a and b differ, ignoring `#meta`; None if equal."""
    if isinstance(a, dict) and isinstance(b, dict):
        keys = (a.keys() | b.keys()) - {"#meta"}
        for k in sorted(keys):
            if k not in a or k not in b:
                return f"{path}.{k}"
            d = first_diff(a[k], b[k], f"{path}.{k}")
            if d:
                return d
        return None
    if isinstance(a, list) and isinstance(b, list):
        for i, (x, y) in enumerate(zip(a, b)):
            d = first_diff(x, y, f"{path}[{i}]")
            if d:
                return d
        return None if len(a) == len(b) else f"{path}[{min(len(a), len(b))}]"
    return None if a == b else path


def trace_diff(committed, fresh):
    """First differing path between two traces' vars+states, or None."""
    pick = ("vars", "states")
    return first_diff({k: committed.get(k) for k in pick}, {k: fresh.get(k) for k in pick})


def self_check():
    a = {"#meta": {"t": 1}, "vars": ["x"], "states": [{"#meta": {"i": 0}, "x": {"m": 1}}]}
    b = {"#meta": {"t": 2}, "vars": ["x"], "states": [{"#meta": {"i": 9}, "x": {"m": 1}}]}
    assert trace_diff(a, b) is None
    b["states"][0]["x"]["n"] = 2
    assert trace_diff(a, b) == "$.states[0].x.n"
    b["states"].append({})
    assert trace_diff(a, b) == "$.states[0].x.n"
    del b["states"][0]["x"]["n"]
    assert trace_diff(a, b) == "$.states[1]"


def main() -> int:
    self_check()
    scripts = json.loads((REPO / "package.json").read_text())["scripts"]
    with tempfile.TemporaryDirectory(prefix="freeze-check-") as tmp:
        out = Path(tmp)
        for name, cmd in scripts.items():
            if not name.startswith("model:freeze") or name == "model:freeze-check":
                continue
            cmd = cmd.replace(TRACES, f"{out}/")
            for target in re.findall(r"--out-itf='?([^' ]+)", cmd):
                Path(target).parent.mkdir(parents=True, exist_ok=True)
            if subprocess.run(cmd, shell=True, cwd=REPO, capture_output=True).returncode:
                print(f"freeze command failed: {name}")
                return 1
        committed = {p.relative_to(REPO / TRACES) for p in (REPO / TRACES).rglob("*.itf.json")}
        fresh = {p.relative_to(out) for p in out.rglob("*.itf.json")}
        bad = [f"committed trace no command produces: {r}" for r in sorted(committed - fresh)]
        bad += [f"produced trace not committed: {r}" for r in sorted(fresh - committed)]
        for rel in sorted(committed & fresh):
            d = trace_diff(json.loads((REPO / TRACES / rel).read_text()), json.loads((out / rel).read_text()))
            if d:
                bad.append(f"stale trace: {rel} at {d}")
    for line in bad:
        print(line)
    print(f"freeze-check: {len(committed)} committed, {len(bad)} problem(s)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
