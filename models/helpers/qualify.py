#!/usr/bin/env python3
"""Turn star and named imports into module-qualified references in the Quint corpus.

ADR-0019 makes the module the namespace. The tool works only from `quint parse`
output: the `table` maps each use-site id to its definition, with
`importedFrom`, and the source map gives each id its file, start and inclusive
end (JavaScript string offsets).

  qualify.py rewrite FILE...   rewrite each file in place, re-parse, prove the IR unchanged
  qualify.py count FILE...     read-only: sites per kind, top files, unplaceable sites
  qualify.py selfcheck         rewrite tiny modules in a temp dir and check each site kind
  qualify.py rename [--dry] module::Old=New...
                               rename one definition and its sites in models/, then prove it

Rename rule: the definition (a type, a pure val or def, or a sum constructor)
and every site the table resolves to it, written bare or through an alias
(`alias::Old`), plus named imports of it. A constructor also renames its match
labels, taken from the matches whose labels fit its sum type and no other loaded
one; a constructor whose tag is in a committed ITF trace is refused, as traces
stay byte-identical. Proof: every .qnt naming Old re-parses, its IR equals the
before-IR with the rename applied, each use site resolves as before, and each
match's labels fit a loaded sum type. Quint's typecheck still has the last word
on name clashes.

Rewrite rule: a use site reached through a star import (`import X.* from "p"`)
or a named import (`import X.name from "p"`) becomes `X::name`. In each module,
the imports of X collapse onto one plain import: an existing plain import of X
stays (its `as` alias becomes the qualifier), otherwise the first star or named
import becomes `import X from "p"`; the other star and named imports of X go.
Match labels have no table entry and stay bare: quint rejects `m::Label` in a
match arm (QNT008). A site the tool cannot place is reported and fails the run.
Limit: a star import also gives the importing module the imported top-level
names, so a module that a command runs by name (for example `--main` taking
`init` and `step` from a star import) can lose them in the rewrite. The
per-file proof does not see that; run such a module's command to check it.
"""

import collections
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]  # models/helpers/ -> repo root
# Notes that do not stop a rewrite: an unused star import still becomes plain.
HARMLESS = {"star-import-unused"}


def parse(path):
    with tempfile.TemporaryDirectory(prefix="qualify-") as scratch:
        out, source_map = Path(scratch) / "parse.json", Path(scratch) / "map.json"
        result = subprocess.run(
            ["pnpm", "exec", "quint", "parse", str(path), "--out", str(out), "--source-map", str(source_map)],
            cwd=REPO, capture_output=True, text=True,
        )
        if result.returncode:
            # With --out, quint writes its errors into the output file.
            errors = json.loads(out.read_text()).get("errors", []) if out.exists() else []
            raise SystemExit(f"parse failed: {path}\n{result.stdout}{result.stderr}{errors}")
        return json.loads(out.read_text()), json.loads(source_map.read_text())


def nodes(tree, found):
    """Every dict carrying an id, grouped by id (type and expression ids can collide)."""
    if isinstance(tree, dict):
        if "id" in tree:
            found[tree["id"]].append(tree)
        for value in tree.values():
            nodes(value, found)
    elif isinstance(tree, list):
        for value in tree:
            nodes(value, found)
    return found


def kind_of(definition):
    if definition["kind"] == "typedef":
        return "type"
    body = definition.get("expr", {})
    if body.get("kind") == "lambda":
        body = body["expr"]
    if body.get("kind") == "app" and body.get("opcode") == "variant":
        return "constructor"
    return "operator/val"


def place(source, span, node, name, start, end):
    """The offset where the use site `node`, written `name`, sits in its span
    [start, end), or a problem string when the text does not show it."""
    method_style = node["kind"] == "app" and node["args"] and span(node["args"][0]["id"])[1]["index"] == start
    if source[start:end] == name:  # a name, a constant type or a nullary reference
        return start
    if not method_style and source.startswith(name, start) and source[start + len(name)] in "([":  # f(..) or T[..]
        return start
    if method_style:  # receiver.name(...): the name follows the receiver's span
        receiver_end = span(node["args"][0]["id"])[2]["index"] + 1
        # Only whitespace and the dot sit between the receiver's span and the name.
        dot = re.compile(r"\s*\.\s*").match(source, receiver_end)
        if not (dot and source.startswith(name, dot.end())):
            return "method-name-not-after-receiver"
        return dot.end()
    return "span-text-mismatch"


def plan(path):
    """(edits, rows, problems, imports, before): edits are (start, end_exclusive, text)."""
    parsed, source_map = parse(path)
    source = Path(path).read_text()
    files = {int(key): value for key, value in source_map["sourceIndex"].items()}
    this_file = own_file(source_map, path)
    span = lambda node_id: source_map["map"][str(node_id)]
    modules = [module for module in parsed["modules"] if span(module["id"])[0] == this_file]
    index = nodes(modules, collections.defaultdict(list))
    # Per module, the file imports of one module form a group; its star and
    # named imports map to the qualifier of the import the group keeps.
    groups = collections.defaultdict(list)
    for module in modules:
        for declaration in module["declarations"]:
            if declaration["kind"] == "import" and "fromSource" in declaration:
                groups[(module["id"], declaration["protoName"])].append(declaration)
    qualifiers, removed, imports = {}, set(), {}
    for group in groups.values():
        unqualified = [declaration for declaration in group if "defName" in declaration]
        if not unqualified:
            continue
        keeper = next((declaration for declaration in group if "defName" not in declaration), group[0])
        for declaration in unqualified:
            qualifiers[declaration["id"]] = keeper.get("qualifiedName", keeper["protoName"])
            imports[declaration["id"]] = declaration
            if declaration is not keeper:
                removed.add(declaration["id"])
    edits, rows, problems, used = [], [], [], collections.Counter()
    for key, definition in parsed["table"].items():
        imported = definition.get("importedFrom") or {}
        file_index, start, end = span(key)
        where = f"{path}:{start['line'] + 1}"
        if file_index == this_file and imported.get("kind") == "instance" and "qualifiedName" not in imported:
            # `import m(N = v).* from ...` needs an alias a human picks, not a rewrite.
            problems.append(("site-via-instance-star-import", where, f"{imported['protoName']}.{definition['name']}"))
        if file_index != this_file or imported.get("kind") != "import" or "defName" not in imported:
            continue
        name, module_name, start, end = definition["name"], qualifiers.get(imported["id"]), start["index"], end["index"] + 1
        # The definition must live in the imported module's own file (no re-exports).
        defining_file = files.get(span(definition["id"])[0], "")
        if imported["id"] not in imports or Path(defining_file).stem != Path(imported["fromSource"]).name:
            problems.append(("def-not-in-imported-module", where, name))
            continue
        node = next((n for n in index[int(key)] if n.get("name") == name or n.get("opcode") == name), None)
        if node is None:
            problems.append(("no-ast-node", where, name))
            continue
        at = place(source, span, node, name, start, end)
        if isinstance(at, str):
            problems.append((at, where, name))
            continue
        edits.append((at, at + len(name), f"{module_name}::{name}"))
        rows.append((kind_of(definition), module_name, name, int(key)))
        used[imported["id"]] += 1
    for import_id, declaration in imports.items():
        _, start, end = span(import_id)
        start, end, line = start["index"], end["index"] + 1, start["line"] + 1
        text = source[start:end]
        shape = re.fullmatch(r'import (\w+)\.(\*|\w+) from ("[^"]*")', text)  # the import statement's own span
        if not shape:
            problems.append(("import-shape", f"{path}:{line}", text))
            continue
        if import_id not in removed:
            edits.append((start, end, f"import {shape[1]} from {shape[3]}"))
        else:
            # A removed import takes its whole line when nothing else sits on it.
            line_start, line_end = source.rfind("\n", 0, start) + 1, source.find("\n", end)
            if not source[line_start:start].strip() and not source[end:line_end].strip():
                start, end = line_start, line_end + 1
            edits.append((start, end, ""))
        if declaration["defName"] == "*" and not used[import_id]:
            problems.append(("star-import-unused", f"{path}:{line}", declaration["protoName"]))
    return edits, rows, problems, imports, (parsed, source_map, modules, this_file, removed)


def normalise(modules, qualified, removed):
    """The before-IR with the rewrite applied by name: qualified references, the
    kept import plain, the removed imports dropped."""
    modules = json.loads(json.dumps(modules))
    for module in modules:
        module["declarations"] = [
            declaration for declaration in module["declarations"]
            if not (declaration["kind"] == "import" and declaration["id"] in removed)
        ]
    for node in [node for group in nodes(modules, collections.defaultdict(list)).values() for node in group]:
        names = qualified.get(node["id"])
        if names and node.get("name") == names[1]:
            node["name"] = names[0]
        elif names and node.get("opcode") == names[1]:
            node["opcode"] = names[0]
        if node.get("kind") == "import" and "defName" in node:
            del node["defName"]
    return modules


def same_shape(before, after, renaming):
    """True when two IR trees differ only by a consistent renaming of ids, which
    lands in `renaming` (before id -> after id)."""
    if isinstance(before, dict) and isinstance(after, dict):
        if before.keys() != after.keys():
            return False
        for key in before:
            if key == "id":
                if renaming.setdefault(before["id"], after["id"]) != after["id"]:
                    return False
            elif not same_shape(before[key], after[key], renaming):
                return False
        return True
    if isinstance(before, list) and isinstance(after, list):
        return len(before) == len(after) and all(same_shape(b, a, renaming) for b, a in zip(before, after))
    return before == after


def in_source_order(modules, source_map):
    """Modules and their declarations sorted by source offset: quint's parse
    order of declarations does not follow the text."""
    offset = lambda node: source_map["map"][str(node["id"])][1]["index"]
    return [
        {**module, "declarations": sorted(module["declarations"], key=offset)}
        for module in sorted(modules, key=offset)
    ]


def own_file(source_map, path):
    return next(int(key) for key, value in source_map["sourceIndex"].items() if Path(value) == Path(path).resolve())


def resolutions(parsed, source_map, this_file, rename):
    """Each use site in the file, by renamed id, with its definition: a renamed id
    when the definition is in the file, else its file and offset; plus name and kind."""
    found = {}
    for key, definition in parsed["table"].items():
        if source_map["map"][key][0] != this_file:
            continue
        file_index, start, _ = source_map["map"][str(definition["id"])]
        target = ("this file", rename(definition["id"])) if file_index == this_file else (
            source_map["sourceIndex"][str(file_index)], start["index"])
        found[rename(int(key))] = (*target, definition["name"], definition["kind"])
    return found


def rewrite(path):
    edits, rows, problems, imports, (parsed_before, map_before, modules_before, this_file, removed) = plan(path)
    if any(problem[0] not in HARMLESS for problem in problems):
        raise SystemExit(f"refusing to rewrite {path}: {problems}")
    source = Path(path).read_text()
    edits.sort()
    assert all(first[1] <= second[0] for first, second in zip(edits, edits[1:])), "overlapping edits"
    for start, end, text in reversed(edits):
        source = source[:start] + text + source[end:]
    Path(path).write_text(source)
    parsed_after, map_after = parse(path)
    file_after = own_file(map_after, path)
    modules_after = [module for module in parsed_after["modules"] if map_after["map"][str(module["id"])][0] == file_after]
    # Equal means (1) the file's IR after the rewrite, declarations in source
    # order, equals the before-IR with each rewritten site's name or opcode
    # qualified, the kept import made plain and the removed imports dropped, up
    # to a one-to-one renaming of ids (a removed import shifts every later id);
    # and (2) every use site, matched through that renaming, resolves to the same
    # definition: the renamed id in this file, or the same file and offset
    # elsewhere, with the same name and kind.
    qualified = {node_id: (f"{module_name}::{name}", name) for _, module_name, name, node_id in rows}
    renaming = {}
    ir_equal = same_shape(
        in_source_order(normalise(modules_before, qualified, removed), map_before),
        in_source_order(modules_after, map_after), renaming)
    ir_equal = ir_equal and len(set(renaming.values())) == len(renaming)
    resolution_equal = ir_equal and resolutions(parsed_before, map_before, this_file, renaming.get) == resolutions(
        parsed_after, map_after, file_after, lambda node_id: node_id)
    print(f"{path}: {len(rows)} sites, {len(imports)} star or named imports, {len(removed)} removed, "
          f"ir_equal={ir_equal}, resolution_equal={resolution_equal}")
    for problem in problems:
        print("  note:", *problem)
    return ir_equal and resolution_equal


def count(paths):
    kinds, per_file, problems, import_count = collections.Counter(), collections.Counter(), collections.Counter(), 0
    examples = collections.defaultdict(list)
    for path in paths:
        _, rows, found, imports, _ = plan(path)
        import_count += len(imports)
        per_file[path] = len(rows)
        kinds.update(row[0] for row in rows)
        for category, where, what in found:
            problems[category] += 1
            examples[category].append(f"{where} {what}")
    print(f"files={len(paths)} star_or_named_imports={import_count} sites={sum(kinds.values())}")
    for kind, number in kinds.most_common():
        print(f"  {kind}: {number}")
    print("top files:")
    for path, number in per_file.most_common(10):
        print(f"  {number:5d} {path}")
    print("unplaceable sites and notes:")
    for category, number in problems.most_common():
        print(f"  {category}: {number}")
        for example in examples[category]:
            print(f"    {example}")
    return 1 if set(problems) - HARMLESS else 0


def sum_labels(declaration):
    body = declaration.get("type", {})
    return {field["fieldName"] for field in body["fields"]["fields"]} if body.get("kind") == "sum" else set()


def rename(root, spec, trace_roots, dry=False):
    """Rename the definition `module::old=new` and every site quint resolves to it
    in the .qnt files under root, then prove each touched file."""
    module_name, _, names = spec.partition("::")
    old, _, new = names.partition("=")
    word = re.compile(rf"\b{re.escape(old)}\b")
    paths = sorted(str(path.resolve()) for path in Path(root).rglob("*.qnt") if word.search(path.read_text()))
    before = {path: parse(path) for path in paths}
    # A definition is (file, start offset): ids differ from one parse to the next.
    key_of = lambda source_map, node_id: (
        source_map["sourceIndex"][str(source_map["map"][str(node_id)][0])], source_map["map"][str(node_id)][1]["index"])
    target, sums = None, {}
    for parsed, source_map in before.values():
        for module in parsed["modules"]:
            for declaration in module["declarations"]:
                if sum_labels(declaration):
                    sums[key_of(source_map, declaration["id"])] = (module["name"], sum_labels(declaration))
                if module["name"] == module_name and declaration.get("name") == old and declaration["kind"] in ("typedef", "def"):
                    target = (key_of(source_map, declaration["id"]), kind_of(declaration))
    if target is None:
        print(f"rename {spec}: no definition of {old} in module {module_name}")
        return False
    (defining_file, _), kind = target
    owner = None
    if kind == "constructor":
        owner = next(key for key, (module, labels) in sums.items() if module == module_name and old in labels)
        tag = re.compile(rf'"tag"\s*:\s*"{re.escape(old)}"')
        traces = [str(path) for root_dir in trace_roots for path in Path(root_dir).rglob("*.itf.json") if tag.search(path.read_text())]
        if traces:
            print(f"rename {spec}: refused, the tag {old} is in committed traces: {traces}")
            return False
    edits, sites, problems = collections.defaultdict(list), collections.defaultdict(dict), []
    for path, (parsed, source_map) in before.items():
        source = Path(path).read_text()
        this_file = own_file(source_map, path)
        span = lambda node_id: source_map["map"][str(node_id)]
        modules = [module for module in parsed["modules"] if span(module["id"])[0] == this_file]
        index = nodes(modules, collections.defaultdict(list))

        def add(node_id, at, written):
            edits[path].append((at + len(written) - len(old), at + len(written), new))
            sites[path][node_id] = written

        for key, definition in parsed["table"].items():
            if span(key)[0] != this_file or key_of(source_map, definition["id"]) != target[0]:
                continue
            _, start, end = span(key)
            if [start, end] == span(definition["id"])[1:]:
                # Constructors of a renamed sum type carry it as a generated annotation
                # spanning the whole typedef; the definition edit renames it.
                sites[path][int(key)] = old
                continue
            # The name as the site writes it: `old`, or `alias::old`.
            written = lambda n: n.get("name") if str(n.get("name")).split("::")[-1] == old else n.get("opcode")
            node = next((n for n in index[int(key)] if str(written(n)).split("::")[-1] == old), None)
            at = "no-ast-node" if node is None else place(source, span, node, written(node), start["index"], end["index"] + 1)
            if isinstance(at, str):
                problems.append((at, f"{path}:{start['line'] + 1}", old))
                continue
            add(int(key), at, written(node))
        for module in modules:
            for declaration in module["declarations"]:
                start = span(declaration["id"])[1]
                if key_of(source_map, declaration["id"]) == target[0]:
                    head = re.compile(rf"(?:(?:pure\s+)?(?:type|val|def)\s+)?{re.escape(old)}\b").match(source, start["index"])
                    if head:
                        add(declaration["id"], head.end() - len(old), old)
                    else:
                        problems.append(("definition-name-not-at-span", f"{path}:{start['line'] + 1}", old))
                if (declaration["kind"] == "import" and declaration.get("defName") == old and declaration["protoName"] == module_name
                        and str((Path(path).parent / f"{declaration['fromSource']}.qnt").resolve()) == defining_file):
                    head = re.compile(rf"import\s+{re.escape(module_name)}\.{re.escape(old)}\b").match(source, start["index"])
                    if head:
                        add(declaration["id"], head.end() - len(old), old)
                    else:
                        problems.append(("import-shape", f"{path}:{start['line'] + 1}", old))
        # Match labels have no table entry: a match is over the renamed type when
        # its labels fit that sum type and no other sum type this parse loads.
        visible = {key_of(source_map, declaration["id"]) for module in parsed["modules"] for declaration in module["declarations"]}
        for node in [node for group in index.values() for node in group if node.get("opcode") == "matchVariant"]:
            labels = node["args"][1::2]
            values = {label["value"] for label in labels} - {"_"}
            if kind != "constructor" or old not in values:
                continue
            owners = [key for key, (_, sum_type) in sums.items() if key in visible and values <= sum_type]
            where = f"{path}:{span(node['id'])[1]['line'] + 1}"
            if owner not in owners:
                continue
            if owners != [owner]:
                problems.append(("match-type-ambiguous", where, old))
                continue
            label = next(label for label in labels if label["value"] == old)
            at = span(label["id"])[1]["index"]
            if not word.match(source, at):
                problems.append(("match-label-not-at-span", where, old))
                continue
            add(label["id"], at, old)
    count_sites = sum(len(found) for found in sites.values())
    print(f"rename {spec}: {kind}, {count_sites} sites in {len(sites)} files")
    for problem in problems:
        print("  problem:", *problem)
    if problems or dry:
        for path, found in sites.items():
            print(f"  {path}: {len(found)} sites")
        return not problems
    for path, file_edits in edits.items():
        source = Path(path).read_text()
        file_edits.sort()
        assert all(first[1] <= second[0] for first, second in zip(file_edits, file_edits[1:])), "overlapping edits"
        for start, end, text in reversed(file_edits):
            source = source[:start] + text + source[end:]
        Path(path).write_text(source)
    # Offsets in an edited file move by the length change of the edits before them.
    shift = lambda file, at: at + sum(len(text) - (end - start) for start, end, text in edits.get(file, []) if end <= at)
    passed = True
    # Every file that names `old` re-parses, touched or not: a use site left
    # behind no longer resolves, or leaves its match fitting no sum type.
    for path in before:
        renamed = sites.get(path, {})
        parsed_before, map_before = before[path]
        try:
            parsed_after, map_after = parse(path)
        except SystemExit as failure:
            print(f"{path}: {failure}")
            passed = False
            continue
        this_file, file_after = own_file(map_before, path), own_file(map_after, path)
        modules_before = [module for module in parsed_before["modules"] if map_before["map"][str(module["id"])][0] == this_file]
        modules_after = [module for module in parsed_after["modules"] if map_after["map"][str(module["id"])][0] == file_after]
        # Equal means (1) the file's IR after the edit, declarations in source
        # order, equals the before-IR with the renamed definition, each renamed
        # site and each renamed match label carrying the new name, up to a
        # one-to-one renaming of ids; and (2) every use site, matched through that
        # renaming, resolves to the same definition as before, by the new name
        # when it is the renamed one.
        expected = renamed_ir(modules_before, map_before, renamed, old, new, target[0], owner, path)
        renaming = {}
        ir_equal = same_shape(in_source_order(expected, map_before), in_source_order(modules_after, map_after), renaming)
        ir_equal = ir_equal and len(set(renaming.values())) == len(renaming)
        resolution_equal = False
        if ir_equal:
            moved = {}
            for use, (where, at, name, def_kind) in resolutions(parsed_before, map_before, this_file, renaming.get).items():
                if where != "this file":
                    is_target, at = (where, at) == target[0], shift(where, at)
                else:
                    is_target = path == defining_file and key_of(map_after, at) == (path, shift(path, target[0][1]))
                if is_target and name == old:
                    name = new
                elif kind == "constructor" and where == "this file" and name == f"__{old}Param":  # its generated parameter
                    name = f"__{new}Param"
                moved[use] = (where, at, name, def_kind)
            resolution_equal = moved == resolutions(parsed_after, map_after, file_after, lambda node_id: node_id)
        # (3) Each match's labels still fit a sum type the parse loads.
        loaded = [sum_labels(declaration) for module in parsed_after["modules"] for declaration in module["declarations"]]
        matches = [node for group in nodes(modules_after, collections.defaultdict(list)).values() for node in group
                   if node.get("opcode") == "matchVariant"]
        labels_fit = all(any({label["value"] for label in node["args"][1::2]} - {"_"} <= labels for labels in loaded if labels)
                         for node in matches)
        print(f"{path}: {len(renamed)} sites, ir_equal={ir_equal}, resolution_equal={resolution_equal}, labels_fit={labels_fit}")
        passed = passed and ir_equal and resolution_equal and labels_fit
    print(f"rename {spec}: {'PASS' if passed else 'FAIL'}")
    return passed


def renamed_ir(modules, source_map, sites, old, new, target_key, owner, path):
    """The before-IR with the rename applied: each site's name, opcode, import
    name or match label, the definition's name, and for a constructor its
    generated body and its field in the sum type."""
    modules = json.loads(json.dumps(modules))
    key_of = lambda node_id: (path, source_map["map"][str(node_id)][1]["index"])
    for node in [node for group in nodes(modules, collections.defaultdict(list)).values() for node in group]:
        if node.get("kind") in ("typedef", "def") and node.get("name") == old and key_of(node["id"]) == target_key:
            if kind_of(node) == "constructor":
                rename_constructor_body(node["expr"], old, new)
        written = sites.get(node["id"])
        for field in ("name", "opcode", "defName", "value"):
            if written and node.get(field) == written:
                node[field] = written[: -len(old)] + new
        if node.get("kind") == "typedef" and key_of(node["id"]) == owner:
            for field in node["type"]["fields"]["fields"]:
                if field["fieldName"] == old:
                    field["fieldName"] = new
    return modules


def rename_constructor_body(tree, old, new):
    """quint generates `variant("Old", __OldParam)` as a constructor's body."""
    if isinstance(tree, dict):
        if tree.get("kind") == "str" and tree.get("value") == old:
            tree["value"] = new
        if tree.get("name") == f"__{old}Param":
            tree["name"] = f"__{new}Param"
        for value in tree.values():
            rename_constructor_body(value, old, new)
    elif isinstance(tree, list):
        for value in tree:
            rename_constructor_body(value, old, new)


LIBRARY = """module library {
  type Config = { amount: int, tag: str }
  type Verdict = Accepted | Refused(int)
  pure val zero: int = 0
  pure def bump(number: int): int = number + 1
  pure def judge(config: Config): Verdict = if (config.amount > 0) Accepted else Refused(config.amount)
}
"""
STAR = """module user {
  import library.* from "./library"
  pure val total: int = bump(1).bump().bump()
  pure val config: Config = { amount: total .
     bump(), tag: "user" }
  pure def code(verdict: Verdict): int = match verdict { | Accepted => zero | Refused(amount) => amount }
  pure val verdicts: Set[Verdict] = Set(Accepted, Refused(2), judge(config))
  pure def shadow(zero: int): int = zero + 1
}
"""
NAMED = """module named {
  import library.bump from "./library"
  import library.Config from "./library"
  import library.Verdict from "./library"
  pure val config: Config = { amount: bump(1), tag: "named" }
  pure def code(verdict: Verdict): int = match verdict { | Accepted => 1 | Refused(amount) => amount }
}
"""
ALIASED = """module aliased {
  import library.zero from "./library"
  import library as lib from "./library"
  import library.* from "./library"
  pure val total: int = zero + lib::bump(1) + bump(2)
}
"""
# Each case's file, its source, and the text each site kind must read as after the rewrite.
CASES = {
    "user.qnt": (STAR, {
        "plain import": 'import library from "./library"',
        "operator": "= library::bump(1)",
        "method-style call": "library::bump(1).library::bump().library::bump()",
        "method-style call across lines": "total .\n     library::bump(), tag",
        "type use": "pure val config: library::Config",
        "type argument": "Set[library::Verdict]",
        "constructor used as a value": "Set(library::Accepted, library::Refused(2), library::judge(config))",
        "val": "=> library::zero |",
        "match label stays bare": "| Accepted => library::zero | Refused(amount) => amount }",
        "shadowing parameter stays bare": "shadow(zero: int): int = zero + 1",
    }),
    "named.qnt": (NAMED, {
        "named imports collapse onto one plain import": 'module named {\n  import library from "./library"\n  pure val',
        "named operator and type": 'pure val config: library::Config = { amount: library::bump(1), tag: "named" }',
        "named type, match label stays bare": "code(verdict: library::Verdict): int = match verdict { | Accepted => 1 |",
    }),
    "aliased.qnt": (ALIASED, {
        "the alias import stays alone": 'module aliased {\n  import library as lib from "./library"\n  pure val',
        "the alias qualifies named and star sites": "= lib::zero + lib::bump(1) + lib::bump(2)",
    }),
}


SHOP = """module shop {
  type Config = { amount: int, tag: str }
  type Verdict = Accepted | Refused(int)
  pure val zero: int = 0
  pure def judge(config: Config): Verdict = if (config.amount > zero) Accepted else Refused(config.amount)
  pure def code(verdict: Verdict): int = match verdict { | Accepted => zero | Refused(amount) => amount }
}
"""
BUYER = """module buyer {
  import shop.* from "./shop"
  pure val config: Config = { amount: zero, tag: "buyer" }
  pure val verdicts: Set[Verdict] = Set(Accepted, Refused(2))
  pure def score(verdict: Verdict): int = match verdict { | Refused(amount) => amount | _ => zero }
}
"""
NAMED_BUYER = """module named_buyer {
  import shop.Config from "./shop"
  import shop.zero from "./shop"
  pure val config: Config = { amount: zero, tag: "named" }
}
"""
ALIASED_BUYER = """module aliased_buyer {
  import shop as s from "./shop"
  type Local = Refused | Kept
  pure val config: s::Config = { amount: s::zero, tag: "aliased" }
  pure def code(verdict: s::Verdict): int = match verdict { | Accepted => 0 | Refused(amount) => amount }
  pure def local(choice: Local): int = match choice { | Refused => 1 | Kept => 2 }
  pure val refused: s::Verdict = s::Refused(1)
}
"""
TRACE = '{"vars":["v"],"states":[{"v":{"tag":"Accepted","value":{"#tup":[]}}}]}'
# Each rename in order, whether it must pass, and the text each file must read as after them all.
RENAMES = [("shop::Config=Settings", True), ("shop::zero=origin", True), ("shop::Refused=Rejected", True),
           ("shop::Verdict=Outcome", True), ("shop::Accepted=Taken", False)]
RENAMED = {
    "shop.qnt": {
        "type definition": "type Settings = {",
        "val definition": "pure val origin: int = 0",
        "constructor and sum type definitions": "type Outcome = Accepted | Rejected(int)",
        "uses in the defining module": "judge(config: Settings): Outcome = if (config.amount > origin) Accepted else Rejected(config.amount)",
        "match labels in the defining module": "| Accepted => origin | Rejected(amount) => amount }",
    },
    "buyer.qnt": {
        "star-imported type and val": 'config: Settings = { amount: origin, tag: "buyer" }',
        "constructor used as a value": "Set(Accepted, Rejected(2))",
        "match label next to a default": "| Rejected(amount) => amount | _ => origin }",
    },
    "named_buyer.qnt": {
        "named imports": 'import shop.Settings from "./shop"\n  import shop.origin from "./shop"',
        "named uses": 'config: Settings = { amount: origin, tag: "named" }',
    },
    "aliased_buyer.qnt": {
        "aliased type and val": 'config: s::Settings = { amount: s::origin, tag: "aliased" }',
        "aliased constructor and sum type": "refused: s::Outcome = s::Rejected(1)",
        "match labels over the aliased type": "| Accepted => 0 | Rejected(amount) => amount }",
        "another type's constructor and labels stay": "type Local = Refused | Kept",
        "another type's match labels stay": "| Refused => 1 | Kept => 2 }",
    },
}


def selfcheck_rename():
    passed = True
    with tempfile.TemporaryDirectory(prefix="qualify-rename-") as scratch:
        for name, source in [("shop.qnt", SHOP), ("buyer.qnt", BUYER), ("named_buyer.qnt", NAMED_BUYER),
                             ("aliased_buyer.qnt", ALIASED_BUYER), ("traces/run.itf.json", TRACE)]:
            (Path(scratch) / name).parent.mkdir(exist_ok=True)
            (Path(scratch) / name).write_text(source)
        for spec, must_pass in RENAMES:
            if rename(scratch, spec, [Path(scratch) / "traces"]) != must_pass:
                print(f"selfcheck miss: rename {spec} should {'pass' if must_pass else 'be refused'}")
                passed = False
        for name, expected in RENAMED.items():
            text = (Path(scratch) / name).read_text()
            for kind, fragment in expected.items():
                if fragment not in text:
                    print(f"selfcheck miss: {name}: {kind}: want {fragment!r}")
                    passed = False
            print(text, end="")
    return passed


def selfcheck():
    passed = selfcheck_rename()
    with tempfile.TemporaryDirectory(prefix="qualify-selfcheck-") as scratch:
        (Path(scratch) / "library.qnt").write_text(LIBRARY)
        for name, (source, expected) in CASES.items():
            case = Path(scratch) / name
            case.write_text(source)
            unchanged = rewrite(case)
            text = case.read_text()
            missed = [kind for kind, fragment in expected.items() if fragment not in text]
            for kind in missed:
                print(f"selfcheck miss: {name}: {kind}: want {expected[kind]!r}")
            if not unchanged:
                print(f"selfcheck miss: {name}: the IR or the resolution after the rewrite differs")
            print(text, end="")
            passed = passed and unchanged and not missed
    print("selfcheck: PASS" if passed else "selfcheck: FAIL")
    return 0 if passed else 1


def self_check():
    tree = {"id": 1, "kind": "app", "opcode": "f", "args": [{"id": 2, "kind": "name", "name": "x"}]}
    kept, dropped = {"id": 3, "kind": "import", "defName": "f"}, {"id": 4, "kind": "import", "defName": "x"}
    assert normalise([{"id": 0, "declarations": [kept, dropped, tree]}], {1: ("m::f", "f"), 2: ("m::x", "x")}, {4}) == [
        {"id": 0, "declarations": [{"id": 3, "kind": "import"}, {
            "id": 1, "kind": "app", "opcode": "m::f", "args": [{"id": 2, "kind": "name", "name": "m::x"}]}]}]
    renaming = {}
    assert same_shape({"id": 5, "args": [{"id": 6}]}, {"id": 4, "args": [{"id": 5}]}, renaming) and renaming == {5: 4, 6: 5}
    assert not same_shape({"id": 5, "args": [{"id": 5}]}, {"id": 4, "args": [{"id": 3}]}, {})
    assert kind_of({"kind": "def", "expr": {"kind": "lambda", "expr": {"kind": "app", "opcode": "variant"}}}) == "constructor"


if __name__ == "__main__":
    self_check()
    mode, files = (sys.argv + [""])[1], [str(Path(f).resolve()) for f in sys.argv[2:]]
    if mode == "rewrite":
        sys.exit(0 if all([rewrite(f) for f in files]) else 1)
    if mode == "count":
        sys.exit(count(files))
    if mode == "selfcheck":
        sys.exit(selfcheck())
    if mode == "rename":
        dry, specs = "--dry" in sys.argv[2:], [spec for spec in sys.argv[2:] if spec != "--dry"]
        traces = [REPO / "models" / "traces", REPO / "models" / "board"]
        sys.exit(0 if all([rename(REPO / "models", spec, traces, dry) for spec in specs]) else 1)
    sys.exit(__doc__)
