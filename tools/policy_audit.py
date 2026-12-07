#!/usr/bin/env python3
"""Registry mod-policy hash audit (sunrise-org/sunrise-mods MOD-POLICY.md: "no Minecraft game files or assets, and no
tables or values generated from them").

SHA-256 of every tracked non-empty file in the working tree, and of every blob over 100 bytes anywhere in the repository's git
history (`git rev-list --objects --all`), compared with the SHA-256 of every file under assets/ and data/ (plus the
top-level pack.mcmeta and pack.png) of the prepared Sunrise 26.3 client resources. The resources hold the game's
asset, data and shader (assets/minecraft/shaders) files. Standard library only; reads, never writes.

  tools/policy_audit.py [--resources DIR] [--min-size N] [--strict]

Prints the counts and every match (tracked path, or blob id with the paths it has had). Exit 0 unless --strict and
there is a match. A matching hash proves byte-identical content, not copying: the audit lists them so each can be
judged (see docs/releasing.md)."""
import argparse, hashlib, os, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_RES = Path.home() / ".local/share/sunrise-dev/814d486/sunrise-linux-x86_64/.local/sunrise-client/26.3"


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def resource_hashes(res: Path) -> dict:
    files = [res / "pack.mcmeta", res / "pack.png"]
    for sub in ("assets", "data"):
        for dirpath, _, names in os.walk(res / sub):
            files += [Path(dirpath) / n for n in names]
    table = {}
    for f in files:
        if f.is_file():
            table.setdefault(sha(f.read_bytes()), []).append(str(f.relative_to(res)))
    return table


def git(*args) -> bytes:
    return subprocess.run(["git", "-C", str(ROOT), *args], check=True, capture_output=True).stdout


def history_blobs(min_size: int):
    """(blob id, size, sorted paths) for every blob larger than min_size reachable from any ref."""
    paths = {}
    for line in git("rev-list", "--objects", "--all").decode().splitlines():
        oid, _, path = line.partition(" ")
        if path:
            paths.setdefault(oid, set()).add(path)
    oids = list(paths)
    out = subprocess.run(["git", "-C", str(ROOT), "cat-file", "--batch-check=%(objectname) %(objecttype) %(objectsize)"],
                         input="\n".join(oids).encode(), check=True, capture_output=True).stdout.decode()
    for line in out.splitlines():
        oid, kind, size = line.split()
        if kind == "blob" and int(size) > min_size:
            yield oid, int(size), sorted(paths[oid])


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--resources", type=Path, default=DEFAULT_RES, help="the 26.3 client resources directory")
    ap.add_argument("--min-size", type=int, default=100, help="history blobs must be larger than this many bytes")
    ap.add_argument("--strict", action="store_true", help="exit 1 if anything matches")
    args = ap.parse_args()
    if not (args.resources / "assets").is_dir():
        print(f"no resources at {args.resources}", file=sys.stderr)
        return 2
    vanilla = resource_hashes(args.resources)
    print(f"resources: {args.resources}\n  {sum(map(len, vanilla.values()))} asset, data and shader files, "
          f"{len(vanilla)} distinct hashes")

    matches = []
    tracked = [p for p in git("ls-files", "-z").decode().split("\0") if p]
    n_tracked = 0
    for p in tracked:
        f = ROOT / p
        if f.is_file() and not f.is_symlink():
            if f.stat().st_size == 0:  # an empty file (page/.gitkeep) equals the resources' empty marker files
                continue
            n_tracked += 1
            h = sha(f.read_bytes())
            if h in vanilla:
                matches.append(("tracked", p, h, vanilla[h], f.stat().st_size))
    print(f"tracked files hashed: {n_tracked}")

    n_hist = 0
    for oid, size, paths in history_blobs(args.min_size):
        n_hist += 1
        h = sha(git("cat-file", "blob", oid))
        if h in vanilla:
            matches.append(("history", f"{oid[:12]} ({', '.join(paths)})", h, vanilla[h], size))
    print(f"history blobs over {args.min_size} bytes hashed: {n_hist}")

    print(f"matches: {len(matches)}")
    for where, what, h, vpaths, size in matches:
        print(f"  [{where}] {what}  {size} bytes  sha256 {h[:16]}...\n      = {', '.join(vpaths[:3])}"
              + (f" (+{len(vpaths) - 3} more)" if len(vpaths) > 3 else ""))
    return 1 if (matches and args.strict) else 0


if __name__ == "__main__":
    sys.exit(main())
