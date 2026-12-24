#!/usr/bin/env python3
"""Outline or extract named Rust/TS items without neighbours.
Usage:
  sym.py outline <file>... [--tests]
  sym.py show <file> <name>... [--no-docs] [--arm PAT]
  sym.py show <name> [file_or_dir] [--all] [--no-docs] [--arm PAT]
"""
import argparse, os, re, shutil, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXTS = {".rs", ".ts", ".tsx", ".js", ".mjs"}
SKIP = {"node_modules", "target", "dist", "build", "generated", ".git"}
RS_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:unsafe\s+)?(?:async\s+)?(?:const\s+)?(?:extern\s+(?:\"[^\"]*\"\s+)?)?(?:(macro_rules!)\s+|(fn|struct|enum|trait|type|const|static|mod|impl)\b)(.*)$")
TS_RE = re.compile(r"^\s*(export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(function|class|interface|type|enum|const|let)\s+([A-Za-z_$][A-Za-z0-9_$]*)(.*)$")
TS_METH = re.compile(r"^\s*(?:(?:public|private|protected|static|readonly|override|async|get|set)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\(")
TS_SKIP = {"if", "for", "while", "switch", "catch", "return", "new", "typeof", "throw"}

def strip_line(line: str, st: list, rust: bool) -> str:
    out, i, n, q = [], 0, len(line), None
    while i < n:
        c = line[i]
        if st[1] is not None:
            end = '"' + "#" * st[1]
            if (j := line.find(end, i)) < 0: break
            st[1], i = None, j + len(end); continue
        if st[0] > 0:
            if rust and line[i:i+2] == "/*": st[0] += 1; i += 2
            elif line[i:i+2] == "*/": st[0] -= 1; i += 2
            else: i += 1
            continue
        if q:
            i += 2 if c == "\\" and i + 1 < n else 1
            if c == q: q = None
            continue
        if line[i:i+2] == "//": break
        if line[i:i+2] == "/*": st[0] = 1; i += 2; continue
        if rust and c in "rb" and (i == 0 or not (line[i-1].isalnum() or line[i-1] == "_")):
            if (m := re.match(r'b?r(#*)"', line[i:])): st[1] = len(m.group(1)); i += len(m.group(0)); continue
        if c == '"' or (not rust and c in "'`"): q = c; i += 1; continue
        if rust and c == "'":
            if i + 2 < n and line[i+1] != "\\" and line[i+2] == "'": i += 3; continue
            if i + 3 < n and line[i+1] == "\\" and line[i+3] == "'": i += 4; continue
            if i + 4 < n and line[i+1] == "\\" and line[i+2] in "xu" and (j := line.find("'", i + 2)) >= 0: i = j + 1; continue
        out.append(c); i += 1
    return "".join(out)

def impl_name(rest: str) -> str:
    return re.sub(r"\s+", " ", re.sub(r"^<[^>]*>\s*", "", rest.split("{", 1)[0].split("where", 1)[0].strip())).strip()

def attr_start(lines: list[str], idx0: int) -> int:
    i, blk = idx0, False
    while i > 0 and (p := lines[i - 1].strip()):
        if blk: i -= 1; blk = "/*" not in p
        elif p.startswith(("#[", "///")): i -= 1
        elif p.endswith("*/") and ("/**" in p or p.startswith("*")): i -= 1; blk = "/*" not in p
        else: break
    return i + 1

def parse_items(path: Path) -> tuple[list[str], list[dict]]:
    lines = path.read_text(errors="replace").splitlines(keepends=True)
    n, rust, cum = len(lines), path.suffix == ".rs", [0]
    for ln in lines: cum.append(cum[-1] + len(ln))
    items, stack, st, depth, pend, cfg_test = [], [], [0, None], 0, None, False
    def close(it, end_ln): it["end"], it["chars"] = end_ln, cum[end_ln] - cum[it["start"] - 1]; items.append(it)
    def open_or_close(it, cl, ln_no):
        if it["kind"] == "macro_rules!":
            for op, cp in (("{", "}"), ("(", ")"), ("[", "]")):
                if op in cl:
                    bal = cl.count(op) - cl.count(cp)
                    close(it, ln_no) if bal <= 0 else stack.append((depth, it, op, cp, bal))
                    return True
            return False
        if "{" in cl:
            if it["kind"] == "impl": it["name"] = impl_name(it.get("buf", ""))
            close(it, ln_no) if cl.count("{") <= cl.count("}") else stack.append((depth, it, "{", "}", 0))
            return True
        if cl.rstrip().endswith(";") and it["kind"] not in ("impl", "trait", "enum"): close(it, ln_no); return True
        return False
    for ln_no, raw in enumerate(lines, 1):
        cl = strip_line(raw, st, rust); sc = cl.strip()
        if rust and re.match(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", sc): cfg_test = True
        if pend is not None:
            if pend["kind"] == "impl": pend["buf"] = pend.get("buf", "") + " " + sc
            if open_or_close(pend, cl, ln_no): pend = None
        elif stack and stack[-1][1]["kind"] == "enum" and depth == stack[-1][0] + 1 and sc and not sc.startswith(("#[", "}")):
            if (vm := re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\b", sc)):
                en = stack[-1][1]; en["variants"] = en.get("variants", 0) + 1
                vit = {"kind": "variant", "name": vm.group(1), "parent": en["name"], "start": attr_start(lines, ln_no - 1), "sig": ln_no, "depth": depth, "in_test": en.get("in_test", False)}
                if cl.count("{") > cl.count("}"): stack.append((depth, vit, "{", "}", 0))
                elif cl.count("(") > cl.count(")"): stack.append((depth, vit, "(", ")", cl.count("(") - cl.count(")")))
                else: close(vit, ln_no)
        else:
            it, parent = None, next((s[1]["name"] for s in reversed(stack) if s[1]["kind"] in ("impl", "trait", "mod", "class", "interface")), None)
            in_test = cfg_test or any(s[1].get("in_test") for s in stack)
            if rust and (m := RS_RE.match(cl)):
                kind, rest = m.group(1) or m.group(2), m.group(3).strip()
                if kind == "impl": it = {"kind": "impl", "name": impl_name(rest), "buf": rest, "parent": parent}
                elif (nm := re.match(r"([A-Za-z_][A-Za-z0-9_]*)", rest)): it = {"kind": kind, "name": nm.group(1), "parent": parent}
            elif not rust:
                if depth == 0 and (m := TS_RE.match(cl)) and (m.group(2) not in ("const", "let") or m.group(1) or re.search(r"=>|function\b|\{|\[", m.group(4))):
                    it = {"kind": m.group(2), "name": m.group(3), "parent": parent}
                elif stack and stack[-1][1]["kind"] == "class" and depth == stack[-1][0] + 1 and (mm := TS_METH.match(cl)) and mm.group(1) not in TS_SKIP and "{" in cl:
                    it = {"kind": "method", "name": mm.group(1), "parent": stack[-1][1]["name"]}
            if it:
                it.update(start=attr_start(lines, ln_no - 1), sig=ln_no, depth=depth, in_test=in_test or (it["kind"] == "mod" and it["name"] == "tests"))
                cfg_test = False
                if not open_or_close(it, cl, ln_no): pend = it
        if stack and stack[-1][2] != "{":
            d0, it0, op, cp, bal = stack[-1]
            if it0["sig"] != ln_no:
                bal += cl.count(op) - cl.count(cp)
                if bal <= 0: stack.pop(); close(it0, ln_no)
                else: stack[-1] = (d0, it0, op, cp, bal)
        depth = max(0, depth + cl.count("{") - cl.count("}"))
        while stack and stack[-1][2] == "{" and depth <= stack[-1][0]: close(stack.pop()[1], ln_no)
    for _, it0, _, _, _ in reversed(stack): close(it0, n)
    items.sort(key=lambda x: (x["start"], -x["end"]))
    return lines, items

def qname(it: dict) -> str:
    if it["kind"] == "impl": return f"impl {it['name']}"
    return f"{it['parent'].split(' for ')[-1].split('<')[0].strip()}::{it['name']}" if it["parent"] else it["name"]

def fsz(c: int) -> str: return f"{c/1000:.1f}k" if c >= 1000 else f"{c}c"
def label(it: dict) -> str: return qname(it) if it["kind"] == "impl" else f"{it['kind']} {qname(it)}"
def relp(p: Path) -> str: return os.path.relpath(p, ROOT) if p.is_relative_to(ROOT) else str(p)

def fmt_outline(path: Path, show_tests: bool = False) -> str:
    lines, items = parse_items(path)
    out = [f"{relp(path)} ({len(lines)}L {fsz(sum(len(l) for l in lines))})"]
    for it in items:
        if it["kind"] == "variant" or (not show_tests and it.get("in_test") and not (it["kind"] == "mod" and it["depth"] == 0)): continue
        nm = it["name"] if (it["parent"] and it["depth"] > 0 and it["kind"] != "impl") else qname(it)
        ks = "" if it["kind"] == "impl" else f"{it['kind']} "
        out.append(f"{'  '*min(it['depth'],3)}{it['start']}-{it['end']} {it['end']-it['start']+1}L/{fsz(it['chars'])} {ks}{nm}{' ['+str(it['variants'])+'v]' if it.get('variants') else ''}")
    return "\n".join(out)

def match_item(it: dict, q: str) -> bool:
    q = q.strip()
    if q.startswith("impl "): return it["kind"] == "impl" and q[5:].strip() in it["name"]
    if "::" in q: pq, nq = q.rsplit("::", 1); return it["name"] == nq and it["parent"] is not None and pq in it["parent"]
    return it["name"] == q

def extract_arms(lines: list[str], it: dict, pat: str, no_docs: bool) -> str:
    st, depth, ms, arms, cur, astart = [0, None], 0, [], [], None, None
    for ln in range(it["sig"], it["end"] + 1):
        cl = strip_line(lines[ln - 1], st, True); sc = cl.strip()
        if ms and cur is None and sc:
            if astart is None and depth == ms[-1][0] + 1 and not sc.startswith("}"): astart = ln
            if "=>" in cl and depth + cl.split("=>", 1)[0].count("{") - cl.split("=>", 1)[0].count("}") == ms[-1][0] + 1:
                cur = [astart or ln, ln, ms[-1][1], ms[-1][0] + 1]; astart = None
        if re.search(r"\bmatch\b", cl) and "{" in cl and cur is None: ms.append([depth, ln]); astart = None
        depth = max(0, depth + cl.count("{") - cl.count("}"))
        if cur is not None:
            cur[1] = ln
            if depth <= cur[3] and sc.endswith((",", "}")): arms.append(tuple(cur)); cur = None
        while ms and depth <= ms[-1][0]:
            if cur is not None: cur[1] = ln - 1; arms.append(tuple(cur)); cur = None
            ms.pop(); astart = None
    if not (hits := [a for a in arms if re.search(pat, "".join(lines[a[0] - 1 : a[1]]))]): return ""
    sig_end = it["sig"]
    while sig_end < it["end"] and "{" not in lines[sig_end - 1]: sig_end += 1
    out, last_m = [f"{ln}|{lines[ln - 1].rstrip()}" for ln in range(it["sig"], sig_end + 1)], None
    for a_s, a_e, m_ln, _ in hits:
        if m_ln != last_m: out.append(f"... {m_ln}|{lines[m_ln - 1].rstrip()}"); last_m = m_ln
        out += [f"{ln}|{r}" for ln in range(a_s, a_e + 1) for r in (lines[ln - 1].rstrip(),) if not (no_docs and r.lstrip().startswith("///"))]
    return "\n".join(out)

def fmt_item(path: Path, lines: list[str], it: dict, no_docs: bool = False, arm: str | None = None) -> str:
    hdr = f"=== {relp(path)}:{it['start']}-{it['end']} ({label(it)}) ==="
    if arm and (body := extract_arms(lines, it, arm, no_docs)): return hdr + "\n" + body
    return "\n".join([hdr] + [f"{ln}|{r}" for ln in range(it["start"], it["end"] + 1) for r in (lines[ln - 1].rstrip(),) if not (no_docs and r.lstrip().startswith(("///", "//!")))])

def find_files(q: str, scope: Path) -> list[Path]:
    if scope.is_file(): return [scope]
    needle = q[5:].strip().split()[0] if q.startswith("impl ") else q.rsplit("::", 1)[-1]
    if shutil.which("rg"):
        cmd = ["rg", "-l", "--fixed-strings", "-w", needle] + [x for e in sorted(EXTS) for x in ("-g", f"*{e}")] + [x for d in sorted(SKIP) for x in ("-g", f"!{d}/**")] + [str(scope)]
        return [Path(p) for p in subprocess.run(cmd, capture_output=True, text=True).stdout.splitlines() if p]
    return [p for p in scope.rglob("*") if p.suffix in EXTS and not (SKIP & set(p.parts))]

def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Outline or extract named Rust/TS items.")
    ap.add_argument("cmd", choices=["outline", "show"]); ap.add_argument("args", nargs="+")
    ap.add_argument("--no-docs", action="store_true"); ap.add_argument("--arm", help="match-arm regex")
    ap.add_argument("--all", action="store_true"); ap.add_argument("--tests", action="store_true")
    ns = ap.parse_args(argv)
    if ns.cmd == "outline":
        for a in ns.args:
            p = Path(a) if Path(a).is_file() else ROOT / a
            if not p.is_file(): print(f"not found: {a}", file=sys.stderr); return 2
            print(fmt_outline(p, ns.tests))
        return 0
    first = Path(ns.args[0]) if Path(ns.args[0]).exists() else ROOT / ns.args[0]
    scope, queries = (first, ns.args[1:]) if (first.is_file() and len(ns.args) >= 2) else ((Path(ns.args[1]) if Path(ns.args[1]).exists() else ROOT / ns.args[1]) if len(ns.args) >= 2 else ROOT / "packages", [ns.args[0]])
    if not scope.exists(): scope = ROOT / "packages"
    rc = 0
    for q in queries:
        hits = [(fp, lines, it) for fp in find_files(q, scope) for lines, items in [parse_items(fp)] for it in items if match_item(it, q)]
        if not hits: print(f"no item matched: {q}", file=sys.stderr); rc = 1
        elif len(hits) == 1 or ns.all or scope.is_file():
            for fp, lines, it in hits: print(fmt_item(fp, lines, it, ns.no_docs, ns.arm))
        else:
            print(f"{len(hits)} matches for '{q}' (pass file or --all):")
            for fp, _, it in hits: print(f"  {relp(fp)}:{it['start']}-{it['end']} {it['end']-it['start']+1}L/{fsz(it['chars'])} {label(it)}")
    return rc

if __name__ == "__main__":
    raise SystemExit(main())
