#!/usr/bin/env python3
"""Publish a Pyxis update channel in the static layout sysupdate reads (plan §4.1).

Layout, per channel (dev, beta, stable):

    <base>/<channel>/pyxis_<ver>.root.raw.xz    root partition image
    <base>/<channel>/pyxis_<ver>.efi            the UKI
    <base>/<channel>/pyxis_<ver>.boot.tar       or, for a machine a UKI can't start, its
                                                start files (--boot-files)
    <base>/<channel>/pyxis_<ver>.json           {"version", "date", "notes"}
    <base>/<channel>/SHA256SUMS                 sha256sum format, every file above
    <base>/<channel>/SHA256SUMS.gpg             detached, binary signature of SHA256SUMS

Publish a version (copies or compresses the files, rewrites SHA256SUMS over the
whole channel, then signs it):

    scripts/pyxis-update-publish.py --base DIR --channel dev --version 0.7.0-dev1 \\
        --root-image out/root.raw --uki out/pyxis.efi --notes "first dev build" \\
        --gpg-homedir target/keys/update --key <fingerprint from keygen>

A root image already ending in .xz is copied, not compressed again. Compression
uses the xz binary (multithreaded), or Python's lzma where it is missing. xz, not
zstd: trixie's systemd-pull, which sysupdate downloads through, decompresses xz
but writes a zstd stream into the slot as it is.

Check a channel: the signature against a pubring, and every hash. Exit 0 if it
is good, 1 with the problems listed otherwise:

    scripts/pyxis-update-publish.py --base DIR --channel dev \\
        --verify --pubring system/update/import-pubring.dev.gpg

Serve the base over HTTP for the serial harness (guest reaches it as 10.0.2.2).
It binds 127.0.0.1, which is where QEMU's user-mode gateway forwards to. Combines
with a publish:

    scripts/pyxis-update-publish.py --base DIR --serve 8080

Needs gpg (signing) and gpgv (verifying) on PATH. Hashing is hashlib, so
sha256sum is not needed, but `sha256sum -c` reads the output as-is.
"""

import argparse
import datetime
import functools
import hashlib
import http.server
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

SUMS = "SHA256SUMS"
SIG = "SHA256SUMS.gpg"
CHANNELS = ("dev", "beta", "stable")
VERSION_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+-]*$")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def payloads(chan):
    """Every file in the channel the sums cover: all but the sums themselves."""
    return sorted(p for p in chan.iterdir() if p.is_file() and p.name not in (SUMS, SIG))


def copy_to(src, dst):
    if src.resolve() != dst.resolve():
        shutil.copyfile(src, dst)


def compress_to(src, dst):
    if shutil.which("xz"):
        with dst.open("wb") as out:
            subprocess.run(["xz", "-T0", "-6", "-c", str(src)], stdout=out, check=True)
        return
    import lzma
    with src.open("rb") as f, lzma.open(dst, "wb", preset=6) as out:
        shutil.copyfileobj(f, out)


def write_sums(chan):
    lines = "".join(f"{sha256(p)}  {p.name}\n" for p in payloads(chan))
    (chan / SUMS).write_text(lines)


def sign(chan, homedir, key):
    subprocess.run(
        ["gpg", "--homedir", str(homedir), "--batch", "--yes", "--local-user", key,
         "--detach-sign", "--output", str(chan / SIG), str(chan / SUMS)],
        check=True,
    )


def publish(base, args):
    if args.channel is None:
        sys.exit("--version needs --channel")
    if not VERSION_RE.match(args.version):
        sys.exit(f"bad --version {args.version!r}: letters, digits, . _ + - only")
    missing = [f for f in ("root_image", "gpg_homedir", "key") if not getattr(args, f)]
    if not args.uki and not args.boot_files:
        missing.append("uki")
    if missing:
        sys.exit("publish needs " + ", ".join("--" + m.replace("_", "-") for m in missing))

    chan = base / args.channel
    chan.mkdir(parents=True, exist_ok=True)
    stem = f"pyxis_{args.version}"
    root_image = Path(args.root_image)

    root_dst = chan / f"{stem}.root.raw.xz"
    if root_image.suffix == ".xz":
        copy_to(root_image, root_dst)
    else:
        compress_to(root_image, root_dst)
    if args.uki:
        copy_to(Path(args.uki), chan / f"{stem}.efi")
    if args.boot_files:
        copy_to(Path(args.boot_files), chan / f"{stem}.boot.tar")

    meta = {
        "version": args.version,
        "date": datetime.datetime.now(datetime.timezone.utc).date().isoformat(),
        "notes": args.notes or "",
    }
    (chan / f"{stem}.json").write_text(json.dumps(meta, indent=2) + "\n")

    write_sums(chan)
    sign(chan, args.gpg_homedir, args.key)
    print(f"published {stem} to {chan} ({len(payloads(chan))} files in channel)")


def verify(chan, pubring):
    problems = []
    if not (chan / SUMS).is_file() or not (chan / SIG).is_file():
        sys.exit(f"{chan} has no {SUMS} / {SIG}")

    gpgv = subprocess.run(
        ["gpgv", "--keyring", str(pubring), str(chan / SIG), str(chan / SUMS)],
        capture_output=True, text=True,
    )
    if gpgv.returncode != 0:
        problems.append(f"{SUMS} signature does not verify against {pubring}: "
                        + gpgv.stderr.strip())

    listed = {}
    for line in (chan / SUMS).read_text().splitlines():
        digest, _, name = line.partition("  ")
        if not digest or "/" in name or name in ("", ".", ".."):
            problems.append(f"malformed {SUMS} line: {line!r}")
            continue
        listed[name] = digest

    for name, digest in listed.items():
        path = chan / name
        if not path.is_file():
            problems.append(f"{name}: listed but missing")
        elif sha256(path) != digest:
            problems.append(f"{name}: hash mismatch")
    for path in payloads(chan):
        if path.name not in listed:
            problems.append(f"{path.name}: not listed in {SUMS}")

    for problem in problems:
        print(f"FAIL {chan.name}: {problem}", file=sys.stderr)
    if not problems:
        print(f"OK {chan.name}: signature good, {len(listed)} files match")
    return 1 if problems else 0


def serve(base, port):
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(base))
    with http.server.ThreadingHTTPServer(("127.0.0.1", port), handler) as httpd:
        print(f"serving {base} on http://127.0.0.1:{port}/ (Ctrl-C to stop)")
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            pass


def main(argv=None):
    ap = argparse.ArgumentParser(description="Publish, verify or serve a Pyxis update channel.")
    ap.add_argument("--base", required=True, help="update root; channels live under it")
    ap.add_argument("--channel", choices=CHANNELS)
    ap.add_argument("--version", help="publish this version")
    ap.add_argument("--root-image", help="root partition image (.raw, or .raw.xz)")
    ap.add_argument("--uki", help="the unified kernel image (.efi)")
    ap.add_argument("--boot-files", help="a tar of start files, for a machine a UKI can't start")
    ap.add_argument("--notes", help="release notes for pyxis_<ver>.json")
    ap.add_argument("--gpg-homedir", help="GNUPGHOME holding the signing key")
    ap.add_argument("--key", help="signing key id or fingerprint")
    ap.add_argument("--verify", action="store_true", help="check the channel instead of publishing")
    ap.add_argument("--pubring", help="public ring for --verify")
    ap.add_argument("--serve", type=int, metavar="PORT", help="serve --base over HTTP")
    args = ap.parse_args(argv)

    base = Path(args.base)
    if args.verify:
        if not (args.channel and args.pubring):
            ap.error("--verify needs --channel and --pubring")
        return verify(base / args.channel, Path(args.pubring))
    if not (args.version or args.serve):
        ap.error("nothing to do: give --version to publish, --verify, or --serve")

    if args.version:
        base.mkdir(parents=True, exist_ok=True)
        publish(base, args)
    if args.serve:
        serve(base, args.serve)
    return 0


if __name__ == "__main__":
    sys.exit(main())
