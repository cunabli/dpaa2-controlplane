#!/usr/bin/env python3
"""Measure the Quint corpus: IR size per verify target, import graph, Apalache cost.

What: for every `model:verify:*` script in package.json plus the intent
alphabet `compileLaws` target, it compiles the spec exactly as `quint verify`
would submit it (`quint compile --target json` stdout: the flattened main
module plus the `table`/`types`/`effects` maps) and prints one table row per
target. It writes the module import graph of models/ as imports.dot, runs the
graphviz tools over it, and renders imports.svg. With --cost it also runs each
target at depth 1 against a self-started Apalache server under /usr/bin/time,
with WRITE_INTERMEDIATE on, and adds wall time, peak RSS, the verdict, and the
size of the post-inline intermediate spec.

Why: campaign quint-lean-models needs a before-number for every refactor
(bead dpaa2-controlplane-lqs.1.1, ruling R-QLM-3 on bead
dpaa2-controlplane-lqs.1). It only reads models/; captures land in --out-dir.

Usage: python3 -I models/helpers/quint-metrics.py [--out-dir D] [--cost] [--only NAME]
       python3 -I models/helpers/quint-metrics.py --self-check
"""
import argparse
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

SCRIPT = Path(__file__).resolve()
REPO = SCRIPT.parents[2]  # models/helpers/quint-metrics.py -> repo root
APALACHE_VERSION = json.loads((REPO / "package.json").read_text())["config"]["apalache_version"]
APALACHE = Path.home() / f".quint/apalache-dist-{APALACHE_VERSION}/apalache/bin/apalache-mc"
INTENT_TARGET = ("intent_alphabet", "models/intent/alphabet.qnt", "intent_alphabet", "compileLaws")
PORT = 8823  # off quint's default 8822 so a user's own server is never reused
DEFAULT_HEAP = "-Xmx4096m"  # what apalache-mc picks when quint spawns it
INTENT_HEAP = "-Xmx16g"  # bead dpaa2-controlplane-gqf.26 OOMs at 4G and 24G
TIMEOUT_S = 600

VERIFY_RE = re.compile(r"quint verify (\S+) --main=(\S+) --invariant=(\S+)")
MODULE_RE = re.compile(r"^\s*module\s+(\w+)")
IMPORT_RE = re.compile(r"^\s*(?:import|export)\s+([A-Za-z_]\w*)")


def targets() -> list[tuple[str, str, str, str]]:
    """(name, file, main, invariant) for every verify script, then the intent target."""
    scripts = json.loads((REPO / "package.json").read_text())["scripts"]
    out = []
    for key, cmd in scripts.items():
        m = VERIFY_RE.search(cmd)
        if key.startswith("model:verify:") and m:
            out.append((key.removeprefix("model:verify:"), *m.groups()))
    return out + [INTENT_TARGET]


def compact(v) -> str:
    return json.dumps(v, separators=(",", ":"), ensure_ascii=False)


def walk(node):
    """Every dict nested anywhere in a JSON value."""
    stack = [node]
    while stack:
        n = stack.pop()
        if isinstance(n, dict):
            yield n
            stack.extend(n.values())
        elif isinstance(n, list):
            stack.extend(n)


def ir_row(ir: dict) -> dict:
    """IR metrics of one compiled target (see the module docstring)."""
    row = {}
    for key in ("modules", "table", "types", "effects"):
        row[f"{key}_bytes"] = len(compact(ir.get(key, {})).encode())
    for key in ("types", "table"):
        values = ir.get(key, {}).values()
        row[f"{key}_n"] = len(values)
        row[f"{key}_distinct"] = len({json.dumps(v, sort_keys=True) for v in values})
    main = ir["modules"][0]
    row["defs"] = sum(d.get("kind") == "def" for d in main["declarations"])
    variants, fields = set(), set()
    for t in {json.dumps(v, sort_keys=True) for v in ir.get("types", {}).values()}:
        for n in walk(json.loads(t)):
            if n.get("kind") == "sum":
                variants |= {f["fieldName"] for f in n["fields"]["fields"]}
            elif n.get("kind") == "rec":
                fields |= {f["fieldName"] for f in n["fields"]["fields"]}
    used_v, used_f = set(), set()
    for n in walk(main):
        if n.get("kind") != "app":
            continue
        op, args = n["opcode"], n["args"]
        if op == "variant":
            used_v.add(args[0].get("value"))
        elif op == "matchVariant":  # args: scrutinee, then label/handler pairs
            used_v |= {a.get("value") for a in args[1::2]}
        elif op in ("field", "with"):
            used_f.add(args[1].get("value"))
        elif op == "Rec":  # args: name/value pairs
            used_f |= {a.get("value") for a in args[0::2]}
    row["variants"] = f"{len(used_v & variants)}/{len(variants)}"
    row["rec_fields"] = f"{len(used_f & fields)}/{len(fields)}"
    return row


def module_graph(root: Path) -> dict[str, set[str]]:
    """Module -> modules it imports or exports, from the source import lines."""
    graph: dict[str, set[str]] = {}
    for f in sorted(root.rglob("*.qnt")):
        current = None
        for line in f.read_text().splitlines():
            if m := MODULE_RE.match(line):
                current = m.group(1)
                graph.setdefault(current, set())
            elif (m := IMPORT_RE.match(line)) and current:
                graph[current].add(m.group(1))
    for deps in list(graph.values()):
        for d in deps:
            graph.setdefault(d, set())
    return graph


def closure(graph: dict[str, set[str]], root: str) -> set[str]:
    seen, todo = {root}, [root]
    while todo:
        for d in graph[todo.pop()] - seen:
            seen.add(d)
            todo.append(d)
    return seen


def to_dot(graph: dict[str, set[str]]) -> str:
    lines = ["digraph imports {"]
    lines += [f'  "{m}";' for m in sorted(graph)]
    lines += [f'  "{m}" -> "{d}";' for m in sorted(graph) for d in sorted(graph[m])]
    return "\n".join(lines + ["}"]) + "\n"


def _sh(cmd, stdin):
    p = subprocess.run(cmd, input=stdin, capture_output=True, text=True, check=False)
    return p.stdout + p.stderr


def graph_report(graph: dict[str, set[str]], out: Path) -> None:
    dot = out / "imports.dot"
    dot.write_text(to_dot(graph))
    subprocess.run(["dot", "-Tsvg", str(dot), "-o", str(out / "imports.svg")], check=True)
    reduced = _sh(["tred", str(dot)], None)
    print("## import graph")
    print("gc -n -e:", _sh(["/usr/bin/gc", "-n", "-e", str(dot)], None).strip())
    print("tred edges:", _sh(["/usr/bin/gc", "-e"], reduced).split()[0])
    print("sccmap -s:", _sh(["sccmap", "-s", str(dot)], None).strip())
    (out / "sccs.dot").write_text(_sh(["sccmap", "-S", str(dot)], None))
    print("ccomps -s -v:", " ".join(_sh(["ccomps", "-s", "-v", str(dot)], None).splitlines()[-1].split()))
    fan_in = Counter(d for deps in graph.values() for d in deps)
    print("fan-in top 15:", ", ".join(f"{m}={n}" for m, n in
                                       sorted(fan_in.items(), key=lambda kv: (-kv[1], kv[0]))[:15]))


def stat(text: str, label: str) -> str:
    m = re.search(rf"{re.escape(label)}: (.+)", text)
    return m.group(1).strip() if m else "?"


def cost(name: str, file: str, main: str, inv: str, out: Path) -> dict:
    """One depth-1 verify against a self-started Apalache server, both under /usr/bin/time."""
    run = out / name / "apalache"
    run.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, WRITE_INTERMEDIATE="true", OUT_DIR=str(run),
               JVM_ARGS=INTENT_HEAP if name == INTENT_TARGET[0] else DEFAULT_HEAP)
    with open(run / "server.log", "w") as log:
        srv = subprocess.Popen(["/usr/bin/time", "-v", "-o", str(run / "server.time"),
                                str(APALACHE), "server", f"--port={PORT}"],
                               env=env, cwd=run, stdout=log, stderr=subprocess.STDOUT)
    for _ in range(120):
        with socket.socket() as s:
            if s.connect_ex(("localhost", PORT)) == 0:
                break
        time.sleep(1)
    with open(run / "verify.log", "w") as log:
        cli = subprocess.run(["/usr/bin/time", "-v", "-o", str(run / "client.time"),
                              "timeout", str(TIMEOUT_S), "pnpm", "exec", "quint", "verify", file,
                              f"--main={main}", f"--invariant={inv}", "--max-steps=1",
                              f"--server-endpoint=localhost:{PORT}"],
                             cwd=REPO, stdout=log, stderr=subprocess.STDOUT, check=False)
    subprocess.run(["pkill", "-TERM", "-P", str(srv.pid)], check=False)
    srv.wait()
    text = (run / "verify.log").read_text()
    verdict = next((ln.strip() for ln in text.splitlines()
                    if ln.startswith(("[ok]", "[violation]", "[error]", "error:"))), "")
    if cli.returncode == 124:
        verdict = f"TIMEOUT {TIMEOUT_S}s"
    elif not verdict.startswith("[ok]"):
        verdict = f"FAIL exit={cli.returncode} {verdict or '(no verdict text)'}"
    inline = sorted(run.glob("server/*/intermediate/*_OutInlinePass.tla"))
    client, server = (run / "client.time").read_text(), (run / "server.time").read_text()
    return {"wall": stat(client, "Elapsed (wall clock) time (h:mm:ss or m:ss)"),
            "rss_client_kb": stat(client, "Maximum resident set size (kbytes)"),
            "rss_apalache_kb": stat(server, "Maximum resident set size (kbytes)"),
            "inline_tla_bytes": inline[-1].stat().st_size if inline else "none",
            "verdict": verdict}


def self_check() -> None:
    sum_t = {"kind": "sum", "fields": {"kind": "row", "other": {"kind": "empty"}, "fields": [
        {"fieldName": "A", "fieldType": {"kind": "tup"}}, {"fieldName": "B", "fieldType": {"kind": "tup"}}]}}
    rec_t = {"kind": "rec", "fields": {"kind": "row", "other": {"kind": "empty"}, "fields": [
        {"fieldName": "x", "fieldType": sum_t}, {"fieldName": "y", "fieldType": {"kind": "int"}}]}}
    use = {"kind": "app", "opcode": "field", "args": [{"kind": "name", "name": "r"}, {"kind": "str", "value": "x"}]}
    ctor = {"kind": "app", "opcode": "variant", "args": [{"kind": "str", "value": "A"}, use]}
    ir = {"modules": [{"declarations": [{"kind": "def", "expr": ctor}, {"kind": "typedef"}]}],
          "table": {"1": {"n": 1}, "2": {"n": 1}},
          "types": {"1": {"type": rec_t}, "2": {"type": rec_t}, "3": {"type": {"kind": "str"}}}}
    row = ir_row(ir)
    assert (row["defs"], row["types_n"], row["types_distinct"], row["table_distinct"]) == (1, 3, 2, 1), row
    assert (row["variants"], row["rec_fields"]) == ("1/2", "1/2"), row
    with tempfile.TemporaryDirectory() as src:
        (Path(src) / "a.qnt").write_text('module a {\n  import b.* from "./b"\n  import machine(\n    P = 1\n'
                                         '  ).* from "./m"\n}\nmodule c {\n  import a.*\n  export a.*\n}\n')
        g = module_graph(Path(src))
    assert g == {"a": {"b", "machine"}, "c": {"a"}, "b": set(), "machine": set()}, g
    assert closure(g, "c") == {"a", "b", "c", "machine"}
    print("self-check ok")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out-dir", default=str(REPO / "tmp/quint-lean-models/baseline"))
    ap.add_argument("--cost", action="store_true", help="also run Apalache at depth 1 per target")
    ap.add_argument("--only", help="restrict to one target name")
    ap.add_argument("--self-check", action="store_true")
    args = ap.parse_args()
    if args.self_check:
        self_check()
        return 0
    out = Path(args.out_dir).resolve()
    out.mkdir(parents=True, exist_ok=True)
    graph = module_graph(REPO / "models")
    cols = ["bytes", "modules_bytes", "table_bytes", "types_bytes", "effects_bytes", "types_n",
            "types_distinct", "table_n", "table_distinct", "defs", "closure", "variants", "rec_fields"]
    if args.cost:
        cols += ["wall", "rss_client_kb", "rss_apalache_kb", "inline_tla_bytes", "verdict"]
    print("| target | " + " | ".join(cols) + " |")
    print("|" + "---|" * (len(cols) + 1))
    for name, file, mod, inv in targets():
        if args.only and name != args.only:
            continue
        (out / name).mkdir(exist_ok=True)
        ir_path = out / name / "ir.json"
        with open(ir_path, "w") as f, open(out / name / "compile.log", "w") as log:
            ok = subprocess.run(["pnpm", "exec", "quint", "compile", file, f"--main={mod}",
                                 f"--invariant={inv}", "--target=json"],
                                cwd=REPO, stdout=f, stderr=log, check=False).returncode == 0
        if ok:
            row = ir_row(json.loads(ir_path.read_text()))
            row["bytes"] = ir_path.stat().st_size
        else:  # quint prints the unflattened source to stdout on a flattener error
            err = (out / name / "compile.log").read_text().splitlines()
            row = dict.fromkeys(cols, "-") | {"bytes": f"COMPILE FAIL: {err[0] if err else '?'}"}
        row["closure"] = len(closure(graph, mod))
        if args.cost:
            row |= cost(name, file, mod, inv, out)
        print(f"| {name} | " + " | ".join(str(row[c]) for c in cols) + " |", flush=True)
    graph_report(graph, out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
