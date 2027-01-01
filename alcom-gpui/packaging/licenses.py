"""Regenerate the native About page from Cargo's locked runtime dependencies."""
# SPDX-License-Identifier: MPL-2.0

import argparse
import json
import subprocess
from collections import defaultdict
from pathlib import Path

WORKSPACE = Path(__file__).resolve().parents[1]
OUTPUT = WORKSPACE / "src/settings/licenses-data.json"
GUI = WORKSPACE.parent / "vrc-get-gui"
NOTICES = WORKSPACE / "packaging/notices"
TARGETS = {
    f"{arch}-{system}": f"{arch}-{triple}"
    for arch in ("x86_64", "aarch64")
    for system, triple in (
        ("linux", "unknown-linux-gnu"),
        ("macos", "apple-darwin"),
        ("windows", "pc-windows-msvc"),
    )
}


def cargo(command, *args):
    return subprocess.check_output(
        ["cargo", command, "--locked", "--offline", *args], cwd=WORKSPACE, encoding="utf-8"
    )


def dependencies():
    packages = defaultdict(list)
    for target, triple in TARGETS.items():
        tree = cargo(
            "tree", "-p", "alcom-gpui", "--target", triple, "--prefix", "none",
            "--edges", "normal,no-proc-macro", "--format", "{p}",
        )
        # Cargo can repeat a package with a path or a (*) suffix.
        for name, version in {tuple(line.split()[:2]) for line in tree.splitlines()}:
            packages[name, version.removeprefix("v")].append(target)
    return packages


def notices(package, dirs):
    directory = Path(package["manifest_path"]).parent
    prefixes = ("licen", "notice", "copying", "unlicense", "copyright")
    files = [
        path for path in sorted(directory.iterdir(), key=lambda path: path.name)
        if path.is_file() and path.name.lower().startswith(prefixes)
    ]
    license_id = package["license"]
    if not license_id:
        raise ValueError(f"Check the license file for {package['name']}")
    if files:
        return license_id, files
    if package["name"] in ("alcom-core", "alcom-gpui"):
        return license_id, [WORKSPACE.parent / "LICENSE"]
    if package["name"] == "alloc-stdlib":
        # Both crates come from the same Dropbox repository.
        return license_id, [dirs["alloc-no-stdlib"] / "LICENSE"]

    # Some published crates omit the repository's license files. Use the
    # standard terms from serde for a license the crate explicitly offers.
    if "Apache-2.0" in license_id.replace("/", " OR ").split(" OR "):
        return "Apache-2.0", [dirs["serde"] / "LICENSE-APACHE"]
    if license_id == "MIT":
        return "MIT", [dirs["serde"] / "LICENSE-MIT"]
    raise ValueError(f"Check the notices for {package['name']} ({license_id})")


def inventory():
    targets = dependencies()
    metadata = json.loads(cargo("metadata", "--format-version", "1"))
    packages = {}
    for p in metadata["packages"]:
        key = p["name"], p["version"]
        if key in targets:
            if key in packages:
                raise ValueError(f"Multiple sources for {key}")
            packages[key] = p
    if missing := targets.keys() - packages.keys():
        raise ValueError(f"Missing Cargo metadata for {missing}")
    dirs = {p["name"]: Path(p["manifest_path"]).parent for p in packages.values()}
    texts = {}
    groups = defaultdict(list)

    def add(label, files, name, version, url, platforms=()):
        # Store shared terms only once, keeping each crate's own notices together.
        ids = []
        for file in files:
            text = file.read_text(encoding="utf-8").strip()
            ids.append(texts.setdefault(text, len(texts)))
        entry = dict(name=name, version=version, url=url)
        if platforms and len(platforms) != len(TARGETS):
            entry["targets"] = platforms
        groups[label, tuple(ids)].append(entry)

    for name, version in sorted(packages):
        p = packages[name, version]
        label, files = notices(p, dirs)
        url = f"https://crates.io/crates/{name}/{version}" if p["source"] else p["repository"]
        add(label, files, name, version, url, targets[name, version])

    # Assets used directly by GPUI and the optional embedded Unity dependency.
    add("CC-BY-4.0", [GUI / "icon-LICENSE"], "ALCOM Icon", "1.0.0",
        "https://github.com/vrc-get/vrc-get")
    add("ISC", [NOTICES / "lucide-react.txt"], "Lucide icons", "1.88.0",
        "https://www.npmjs.com/package/lucide-react/v/1.88.0")
    add("MIT", [NOTICES / "react-toastify.txt"], "React-Toastify icons", "11.2.0",
        "https://www.npmjs.com/package/react-toastify/v/11.2.0")
    add("MIT", [GUI / "third-party/libxml2-Copyright.txt"], "libxml2", "2.13.9",
        "https://gitlab.gnome.org/GNOME/libxml2")
    return dict(texts=list(texts), licenses=[
        dict(name=label, texts=ids, packages=entries)
        for (label, ids), entries in groups.items()
    ])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if the inventory is stale")
    args = parser.parse_args()
    payload = json.dumps(inventory(), ensure_ascii=False, indent=2) + "\n"
    if args.check:
        if OUTPUT.read_text(encoding="utf-8") != payload:
            raise SystemExit("Run python3 packaging/licenses.py to refresh the native credits.")
    else:
        OUTPUT.write_text(payload, encoding="utf-8")
