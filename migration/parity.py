"""A/B parity harness: legacy clonspacesniffer.exe vs new miga-scan.

Usage: python -I parity.py <legacy.exe> <new.exe> <seed> [<seed> ...] [--tree <dir> ...]

For each seed a deterministic fixture tree is generated (duplicates, near-duplicates
differing only after 16 KiB, empty files, a Cargo build folder, a junction). Both
binaries run every mode with an isolated, empty fingerprint cache. Output order from
worker threads and HashMap iteration is not part of the contract, so lines are
normalised before comparing. Tolerance is exact: every size, path and group must match.
"""
import os, random, subprocess, sys, tempfile, shutil, json
from collections import defaultdict


def build_fixture(root, seed):
    rng = random.Random(seed)
    blobs = [bytes(rng.getrandbits(8) for _ in range(rng.choice([1, 300, 16384, 16385, 40000]))) for _ in range(6)]
    for d in range(rng.randint(4, 9)):
        folder = os.path.join(root, *[f"d{rng.randint(0, 3)}" for _ in range(rng.randint(1, 4))])
        os.makedirs(folder, exist_ok=True)
        for f in range(rng.randint(1, 8)):
            kind = rng.random()
            if kind < 0.5:
                data = rng.choice(blobs)
            elif kind < 0.7:
                base = bytearray(rng.choice(blobs))
                base[-1] ^= 0xFF  # differs only in its last byte
                data = bytes(base)
            elif kind < 0.8:
                data = b""
            else:
                data = bytes(rng.getrandbits(8) for _ in range(rng.randint(1, 5000)))
            with open(os.path.join(folder, f"f{d}_{f}.bin"), "wb") as h:
                h.write(data)
    crate = os.path.join(root, "crate")
    os.makedirs(os.path.join(crate, "target", "debug"), exist_ok=True)
    open(os.path.join(crate, "Cargo.toml"), "w").write("[package]\n")
    open(os.path.join(crate, "target", ".rustc_info.json"), "w").write("{}")
    with open(os.path.join(crate, "target", "debug", "app.exe"), "wb") as h:
        h.write(blobs[0])  # same content as files outside: must not be a candidate
    if os.name == "nt":
        subprocess.run(["cmd", "/c", "mklink", "/J", os.path.join(root, "link"), crate], capture_output=True)


def run(exe, args, cache_dir):
    env = dict(os.environ, LOCALAPPDATA=cache_dir)
    p = subprocess.run([exe, *args], capture_output=True, env=env)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def norm_stdout(text):
    plain, groups = [], defaultdict(list)
    for line in text.splitlines():
        if line.startswith("C\t"):
            _, key, path = line.split("\t", 2)
            groups[key].append(path)
        else:
            plain.append(line)
    by_size = defaultdict(list)
    for key, paths in groups.items():
        by_size[key.split("-")[0]].append(sorted(paths))
    return sorted(plain), {k: sorted(v) for k, v in by_size.items()}


def norm_stderr(text):
    last = {}
    for line in text.splitlines():
        kind, _, rest = line.partition("\t")
        if kind in ("walk", "verify"):
            last[kind] = rest
        elif kind in ("part", "build"):
            last[f"{kind}:{rest.rsplit(chr(9), 1)[-1]}"] = rest
    return last


def norm_report(text):
    """The legacy top-5 picks among equal sizes by thread arrival order, so the
    "largest files" section is compared by sizes only; everything else exactly."""
    out, largest = [], False
    for line in text.splitlines():
        if line.startswith("Archivos más grandes"):
            largest = True
        elif not line.strip():
            largest = False
        elif largest:
            line = line.strip().split("  ")[0]
        out.append(line)
    return sorted(out)


def compare(legacy, new, root):
    diffs = []
    tmp = tempfile.mkdtemp()
    try:
        modes = [("map", ["--map", root]), ("report", [root])]
        for name, args in modes:
            a = run(legacy, args, os.path.join(tmp, "a" + name))
            b = run(new, args, os.path.join(tmp, "b" + name))
            if a[0] != b[0]:
                diffs.append(f"{name}: exit {a[0]} vs {b[0]}")
            if name == "report":
                if norm_report(a[1]) != norm_report(b[1]):
                    diffs.append(f"{name}: stdout differs")
            else:
                if norm_stdout(a[1]) != norm_stdout(b[1]):
                    diffs.append(f"{name}: stdout differs")
                if norm_stderr(a[2]) != norm_stderr(b[2]):
                    diffs.append(f"{name}: stderr differs")
        # Two-step mode: --map --candidates then --dups.
        outs = []
        for side, exe in (("a", legacy), ("b", new)):
            cand = os.path.join(tmp, side + ".cand")
            m = run(exe, ["--map", root, "--candidates", cand], os.path.join(tmp, side + "c"))
            listing = sorted(open(cand, encoding="utf-8").read().splitlines())
            d = run(exe, ["--dups", cand], os.path.join(tmp, side + "c"))
            outs.append((norm_stdout(m[1]), listing, norm_stdout(d[1])))
        if outs[0] != outs[1]:
            diffs.append("candidates/dups differ")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return diffs


def main():
    legacy, new, *rest = sys.argv[1:]
    seeds, trees = [], []
    while rest:
        item = rest.pop(0)
        if item == "--tree":
            trees.append(rest.pop(0))
        else:
            seeds.append(int(item))
    results = {}
    for seed in seeds:
        root = tempfile.mkdtemp(prefix=f"miga-fixture-{seed}-")
        try:
            build_fixture(root, seed)
            results[f"seed {seed}"] = compare(legacy, new, root)
        finally:
            link = os.path.join(root, "link")
            if os.path.isdir(link):
                os.rmdir(link)
            shutil.rmtree(root, ignore_errors=True)
    for tree in trees:
        results[tree] = compare(legacy, new, tree)
    print(json.dumps(results, indent=1))
    failing = sum(1 for d in results.values() if d)
    print(f"{len(results) - failing}/{len(results)} matched")
    sys.exit(1 if failing else 0)


if __name__ == "__main__":
    main()
