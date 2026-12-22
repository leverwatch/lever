#!/usr/bin/env python3
"""Re-checks Lever's reports without Lever.

For every report in fixtures/reports this script re-derives the key facts by
other means and lists any mismatch:

  code     Fetches the contract's Wasm with the Stellar CLI and parses its import
           section here (a separate parser) for update_current_contract_wasm or
           update_current_contract_executable_ref.
  roles    Reads the contract's instance storage with `stellar contract read`
           and finds each role address at the path the report gives.
  signers  Reads each role account from Horizon and recomputes how many keys
           must sign a contract call (medium threshold, ed25519 keys only).
  hostfns  Compares Lever's host-function table with env.json from
           soroban-env-common 30.0.1, the host interface itself.
  shape    Invariants every report must hold (unique role paths, evidence present,
           replace_via consistent with can_replace_own_code).

Reads mainnet live, so a mismatch can also mean the chain changed since the
report was recorded; each mismatch says what was expected and what was found.

usage: scripts/validate.py [--self-test]   (needs python3 and stellar CLI 30+ on PATH)
"""

import csv
import glob
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RPC = "https://rpc.lightsail.network"
HORIZON = "https://horizon.stellar.org"
PASSPHRASE = "Public Global Stellar Network ; September 2015"
ENV_JSON = "https://raw.githubusercontent.com/stellar/rs-soroban-env/v30.0.1/soroban-env-common/env.json"
REPLACE = {("l", "6"), ("l", "j")}


def stellar(*args):
    return subprocess.run(["stellar", *args], capture_output=True, text=True, timeout=120)


def http_json(url):
    req = urllib.request.Request(url, headers={"User-Agent": "lever-validate"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def leb(b, i):
    r = s = 0
    while True:
        x = b[i]
        i += 1
        r |= (x & 0x7F) << s
        s += 7
        if x < 0x80:
            return r, i


def wasm_imports(b):
    """Function imports as (module, name), read straight from the binary."""
    assert b[:4] == b"\0asm", "not wasm"
    i, out = 8, []
    while i < len(b):
        sid = b[i]
        size, i = leb(b, i + 1)
        end = i + size
        if sid == 2:
            n, j = leb(b, i)
            for _ in range(n):
                ml, j = leb(b, j)
                m = b[j : j + ml].decode()
                j += ml
                fl, j = leb(b, j)
                f = b[j : j + fl].decode()
                j += fl
                kind = b[j]
                j += 1
                if kind == 0:
                    _, j = leb(b, j)
                    out.append((m, f))
                elif kind == 1:
                    j += 1
                    flags, j = leb(b, j)
                    _, j = leb(b, j)
                    if flags & 1:
                        _, j = leb(b, j)
                elif kind == 2:
                    flags, j = leb(b, j)
                    _, j = leb(b, j)
                    if flags & 1:
                        _, j = leb(b, j)
                elif kind == 3:
                    j += 2
        i = end
    return out


def render_key(k):
    """Storage key as Lever names it, re-implemented: Admin, Role(x), role=pauser."""
    if "vec" in k and k["vec"]:
        head, rest = render_key(k["vec"][0]), [render_key(x) for x in k["vec"][1:]]
        return head if not rest else f"{head}({', '.join(rest)})"
    if "map" in k and k["map"]:
        return ",".join(f"{render_key(e['key'])}={render_key(e['val'])}" for e in k["map"])
    for t in ("symbol", "string", "address", "u32", "i32", "u64", "i64", "bool"):
        if t in k:
            return str(k[t]).lower() if t == "bool" else str(k[t])
    return "..."


def leaves(path, v, out):
    if "map" in v and v["map"] is not None:
        for e in v["map"]:
            leaves(f"{path}.{render_key(e['key'])}", e["val"], out)
    elif "vec" in v and v["vec"] is not None:
        for n, x in enumerate(v["vec"]):
            leaves(f"{path}[{n}]", x, out)
    elif "address" in v:
        out[path] = v["address"]


def instance_addresses(contract):
    r = stellar("contract", "read", "--id", contract, "--durability", "persistent", "--key-xdr", "AAAAFA==",
                "--rpc-url", RPC, "--network-passphrase", PASSPHRASE, "--output", "json")
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip()[:200])
    inst = json.loads(next(csv.reader([r.stdout]))[1])["contract_instance"]
    out = {}
    for e in inst.get("storage") or []:
        leaves(render_key(e["key"]), e["val"], out)
    return out


def keys_needed(account):
    """Fewest positive-weight ed25519 keys reaching the medium threshold; None if impossible."""
    weights = sorted((min(s["weight"], 255) for s in account["signers"]
                      if s["type"] == "ed25519_public_key" and s["weight"] > 0), reverse=True)
    total = 0
    for n, w in enumerate(weights[:20], start=1):
        total += w
        if total >= account["thresholds"]["med_threshold"]:
            return n, len(weights)
    return None


def shape_errors(name, r):
    errs = []
    paths = [x["path"] for x in r["roles"]]
    if len(paths) != len(set(paths)):
        errs.append(f"{name}: duplicate role paths")
    if not r["evidence"]:
        errs.append(f"{name}: no evidence")
    code = r["code"]
    if code.get("kind") == "wasm" and bool(code["replace_via"]) != bool(code["can_replace_own_code"]):
        errs.append(f"{name}: replace_via and can_replace_own_code disagree")
    for f in r["admin_functions"]:
        if not f.get("who"):
            errs.append(f"{name}: {f['name']} has no who")
    return errs


def check_report(name, r, results):
    contract = r["contract"]
    results.extend(("shape", name, e) for e in shape_errors(name, r))
    if r["code"].get("kind") == "wasm":
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "c.wasm")
            f = stellar("contract", "fetch", "--id", contract, "--rpc-url", RPC, "--network-passphrase", PASSPHRASE, "-o", out)
            if f.returncode != 0:
                results.append(("code", name, f"could not fetch wasm: {f.stderr.strip()[:120]}"))
            else:
                found = bool(REPLACE & set(wasm_imports(open(out, "rb").read())))
                want = r["code"]["can_replace_own_code"]
                if found != want:
                    results.append(("code", name, f"report says can_replace_own_code={want}, imports say {found}"))
    try:
        addrs = instance_addresses(contract)
    except RuntimeError as e:
        results.append(("roles", name, f"could not read storage: {e}"))
        addrs = {}
    for role in r["roles"]:
        if role["path"] == "executable_owner":
            continue
        got = addrs.get(role["path"])
        if got != role["address"]:
            results.append(("roles", name, f"{role['path']}: report {role['address']}, storage {got}"))
        h = role["held_by"]
        if role["address"].startswith("G") and h["kind"] in ("keys", "locked"):
            try:
                acc = http_json(f"{HORIZON}/accounts/{role['address']}")
            except Exception as e:  # a missing account or a failed request is a finding, not a crash
                results.append(("signers", name, f"{role['path']}: could not read account ({e})"))
                continue
            n = keys_needed(acc)
            want = (h["needed"], h["of"]) if h["kind"] == "keys" else None
            if n != want:
                results.append(("signers", name, f"{role['path']}: report {want}, Horizon gives {n}"))


def check_host_fns(results):
    env = http_json(ENV_JSON)
    by_code = {(m["export"], f["export"]): f["name"] for m in env["modules"] for f in m["functions"]}
    src = open(os.path.join(ROOT, "crates/wasm/src/host.rs")).read()
    rows = re.findall(r'module: "(\w)",\s*code: "(\w)",\s*name: "(\w+)"', src)
    if not rows:
        results.append(("hostfns", "host.rs", "could not read Lever's table"))
    for module, code, name in rows:
        if by_code.get((module, code)) != name:
            results.append(("hostfns", "host.rs", f"{module}.{code} is {by_code.get((module, code))} in env.json, Lever says {name}"))
    return len(rows)


def main():
    reports = sorted(glob.glob(os.path.join(ROOT, "fixtures/reports/*.json")))
    if "--self-test" in sys.argv:
        # the checker must catch a planted error before its passes mean anything
        r = json.load(open(reports[0]))
        r["code"]["can_replace_own_code"] = not r["code"]["can_replace_own_code"]
        if r["roles"]:
            r["roles"][0]["address"] = "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF"
        found = []
        check_report("planted", r, found)
        kinds = {k for k, _, _ in found}
        ok = "code" in kinds and (not r["roles"] or "roles" in kinds)
        print("self-test:", "caught the planted errors" if ok else "MISSED a planted error", sorted(kinds))
        return 0 if ok else 1
    results = []
    n = check_host_fns(results)
    print(f"host functions: {n} checked against env.json (soroban-env-common 30.0.1)")
    for path in reports:
        name = os.path.basename(path)[:-5]
        check_report(name, json.load(open(path)), results)
        print(f"{name}: checked")
    if results:
        print(f"\n{len(results)} mismatch(es):")
        for kind, name, msg in results:
            print(f"  [{kind}] {name}: {msg}")
        return 1
    print(f"\nall {len(reports)} reports agree with independent reads")
    return 0


if __name__ == "__main__":
    sys.exit(main())
