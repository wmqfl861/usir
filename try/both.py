"""Which advisories does GitHub know of the packages in the two images that PyPI does not tell of?"""
import concurrent.futures as f
import json
import re
import subprocess
import urllib.error
import urllib.request


def github(pairs, **fields):
    args = ["gh", "api", "--method", "GET", "--paginate", "advisories", "-f", "ecosystem=pip", "-f", "per_page=100"]
    args += ["-f", "affects=" + ",".join(f"{n}@{v}" for n, v in pairs)]
    for k, v in fields.items():
        args += ["-f", f"{k}={v}"]
    out = subprocess.run([*args, "--jq", ".[]"], check=True, capture_output=True, text=True).stdout
    return [json.loads(line) for line in out.splitlines()]


def pypi(pair):
    name, version = pair
    try:
        with urllib.request.urlopen(f"https://pypi.org/pypi/{name}/{version}/json", timeout=30) as answer:
            rows = json.load(answer)["vulnerabilities"]
    except urllib.error.HTTPError as error:
        return pair, set(), str(error)
    return pair, {i for r in rows for i in (r["id"], *r["aliases"])}, None


for image, line in zip(("synapse", "sygnal"), open("try/lists.txt")):
    pairs = json.loads(line)
    with f.ThreadPoolExecutor(8) as pool:
        known = {tuple(p): ids for p, ids, _ in pool.map(pypi, pairs)}
    variants = set()
    for name, version in pairs:
        low = name.lower()
        for n in (name, low, low.capitalize(), re.sub(r"[-_.]+", "-", low), re.sub(r"[-_.]+", "_", low), re.sub(r"[-_.]+", ".", low)):
            variants.add((n, version))
    variants = sorted(variants)
    print("==", image, len(pairs), "packages,", len(variants), "spellings")
    found = {}
    for i in range(0, len(variants), 100):
        for kind in ("reviewed", "malware"):
            for a in github(variants[i : i + 100], type=kind):
                found[a["ghsa_id"]] = a
    everything = set().union(*known.values())
    print("GitHub", len(found), "withdrawn", sum(1 for a in found.values() if a["withdrawn_at"]))
    for i, a in sorted(found.items()):
        if i not in everything:
            names = {(v["package"]["name"], v["vulnerable_version_range"], v["first_patched_version"]) for v in a["vulnerabilities"]}
            print("  only GitHub:", i, a["cve_id"], a["severity"], a["published_at"][:10], "withdrawn", a["withdrawn_at"], names, a["summary"][:80])
    for pair, ids in known.items():
        for i in sorted(ids):
            if i.startswith("GHSA") and i not in found:
                print("  only PyPI:", pair, i)
for i in ("GHSA-fmhg-jj2c-g77v", "GHSA-rfgq-q3w2-pmv2"):
    a = json.loads(subprocess.run(["gh", "api", f"advisories/{i}"], check=True, capture_output=True, text=True).stdout)
    print(i, a["type"], "withdrawn", a["withdrawn_at"], a["updated_at"], a["summary"])
