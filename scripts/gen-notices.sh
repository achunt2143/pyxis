#!/bin/bash
# Generate THIRD_PARTY_NOTICES.md for both geckos (Rust crates + Gecko/fonts)
# and pyxis-experience (npm dependencies).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
EXP="${PYXIS_EXPERIENCE:-$ROOT/../pyxis-experience}"

python3 - "$ROOT" "$EXP" <<'PY'
import json
import pathlib
import subprocess
import sys

root = pathlib.Path(sys.argv[1])
exp = pathlib.Path(sys.argv[2])

# --- 1. geckos: Rust workspace dependencies via cargo metadata ---
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--manifest-path", str(root / "Cargo.toml")],
        text=True,
    )
)
workspace_ids = set(meta.get("workspace_members", []))
pkgs = {}
for pkg in meta.get("packages", []):
    if pkg["id"] in workspace_ids:
        continue
    key = (pkg["name"], pkg["version"])
    pkgs[key] = pkg

lines = [
    "# Third-Party Notices (Pyxis)",
    "",
    "Pyxis code in this repository is licensed under the Apache License, Version 2.0",
    "(see `LICENSE`). Mozilla-derived Gecko/Firefox patches under `gecko/patches/`",
    "remain licensed under the Mozilla Public License Version 2.0 (MPL-2.0, see",
    "`gecko/patches/LICENSE`).",
    "",
    "## Runtime & System Components",
    "",
    "- **Mozilla Firefox / Gecko (Vela)**: MPL-2.0 (see `gecko/patches/LICENSE`).",
    "- **Debian 13 (Trixie) base packages**: GPL / LGPL / MIT / BSD / Apache-2.0 per Debian package copyright (`/usr/share/doc/*/copyright` on the image).",
    "- **opkg 0.10.0**: GPL-2.0-or-later (Yocto Project).",
    "- **Mochi / Lato / DejaVu fonts**: SIL Open Font License 1.1 / Bitstream Vera / DejaVu license.",
    "",
    f"## Rust Crates ({len(pkgs)} resolved dependencies)",
    "",
    "| Crate | Version | License | Repository |",
    "|---|---|---|---|",
]

for (name, ver) in sorted(pkgs):
    pkg = pkgs[(name, ver)]
    lic = pkg.get("license") or pkg.get("license_file") or "Unknown"
    repo = pkg.get("repository") or pkg.get("homepage") or ""
    lines.append(f"| `{name}` | `{ver}` | {lic} | {repo} |")

(root / "THIRD_PARTY_NOTICES.md").write_text("\n".join(lines) + "\n")
print(f"wrote {root / 'THIRD_PARTY_NOTICES.md'} ({len(pkgs)} Rust crates)")

# --- 2. pyxis-experience: npm dependencies ---
if exp.is_dir():
    nm = exp / "node_modules"
    npm_pkgs = {}
    if nm.is_dir():
        for pj in sorted(nm.rglob("package.json")):
            # skip nested test/fixture package.json without name/version
            try:
                data = json.loads(pj.read_text())
            except Exception:
                continue
            name = data.get("name")
            ver = data.get("version")
            if not name or not ver or name.startswith("@pyxis/"):
                continue
            if "/node_modules/" in str(pj.relative_to(nm)):
                # keep unique (name, version)
                pass
            lic = data.get("license")
            if isinstance(lic, dict):
                lic = lic.get("type", "Unknown")
            elif isinstance(lic, list):
                lic = ", ".join(x.get("type", str(x)) if isinstance(x, dict) else str(x) for x in lic)
            if not lic:
                lic = "See package"
            repo = data.get("repository", "")
            if isinstance(repo, dict):
                repo = repo.get("url", "")
            npm_pkgs[(name, ver)] = (lic, str(repo))

    exp_lines = [
        "# Third-Party Notices (Pyxis Experience)",
        "",
        "First-party code in this repository is licensed under the Apache License, Version 2.0 (see `LICENSE`).",
        "",
        "## Bundled UI Frameworks & Fonts",
        "",
        "- **@duyojs/duyo**: Duyo UI framework.",
        "- **remochi**: Remochi component library and bundled Lato font (`SIL OFL 1.1`).",
        "",
        f"## npm Dependencies ({len(npm_pkgs)} packages)",
        "",
        "| Package | Version | License | Repository |",
        "|---|---|---|---|",
    ]
    for (name, ver) in sorted(npm_pkgs):
        lic, repo = npm_pkgs[(name, ver)]
        exp_lines.append(f"| `{name}` | `{ver}` | {lic} | {repo} |")

    (exp / "THIRD_PARTY_NOTICES.md").write_text("\n".join(exp_lines) + "\n")
    print(f"wrote {exp / 'THIRD_PARTY_NOTICES.md'} ({len(npm_pkgs)} npm packages)")
PY
