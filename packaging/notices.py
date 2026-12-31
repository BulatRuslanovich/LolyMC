#!/usr/bin/env python3
"""Collect the locked desktop dependency notices for a single target."""
import argparse
import json
from pathlib import Path
import subprocess


def cargo(command, *args):
    return subprocess.check_output(
        ["cargo", command, "--locked", *args], text=True, encoding="utf-8"
    )


def packages(target):
    metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))
    registry = {(p["name"], "v" + p["version"]): p for p in metadata["packages"]}
    # Include the target's normal dependency closure. Host tools and dev
    # dependencies are audited separately by cargo-deny.
    tree = cargo("tree", "--target", target, "-p", "lolymc-desktop", "--edges",
                 "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
    for key in sorted({tuple(line.split()[:2]) for line in tree.splitlines()}):
        package = registry[key]
        if package["source"]:
            yield package


def licenses(package, dependencies):
    root = Path(package["manifest_path"]).parent
    prefixes = ("license", "licence", "copyright", "copying", "notice", "ofl", "unlicense")
    files = set()
    for path in root.iterdir():
        if path.name.lower().startswith(prefixes):
            if path.is_file():
                files.add(path)
            elif path.is_dir():
                files.update(p for p in path.rglob("*") if p.is_file())
    if package["license_file"]:
        files.add(root / package["license_file"])
    # Published subcrates may only ship the license in the workspace root.
    iced = dependencies["iced"]
    if (not files and package["name"].startswith("iced_")
            and package["repository"] == iced["repository"] and package["license"] == "MIT"):
        root = Path(iced["manifest_path"]).parent
        files.add(root / "LICENSE")
    if (not files and package["name"] == "winapi-x86_64-pc-windows-gnu"
            and package["repository"] == dependencies["winapi"]["repository"]):
        root = Path(dependencies["winapi"]["manifest_path"]).parent
        files.update([root / "LICENSE-APACHE", root / "LICENSE-MIT"])
    if not files and package["name"] == "clipboard-win" and package["license"] == "BSL-1.0":
        # The Boost 1.0 text is identical for both dependencies.
        files.add(Path(dependencies["ryu"]["manifest_path"]).parent / "LICENSE-BOOST")
    if not files:
        raise ValueError(f"Missing license for {package['name']} {package['version']}")
    for path in sorted(files):
        text = path.read_text(encoding="utf-8").strip()
        if not text or "\0" in text:
            raise ValueError(f"Invalid notice in {path}")
        yield text


def collect(target):
    selected = list(packages(target))
    dependencies = {p["name"]: p for p in selected}
    index = [f"Rust dependencies of LolyMC for {target}", ""]
    texts = {}
    for package in selected:
        refs = []
        for license_text in licenses(package, dependencies):
            refs.append(str(texts.setdefault(license_text, len(texts) + 1)))
        name, version = package["name"], package["version"]
        index.extend([f"{name} {version}  ({package['license']})  [{', '.join(refs)}]",
                      f"https://crates.io/crates/{name}/{version}"])
        if name == "option-ext":
            index.append(f"Unmodified MPL-2.0 source https://static.crates.io/crates/{name}/{name}-{version}.crate")
    for body, number in texts.items():
        index.extend(["", f"--- [{number}] ---", body])
    return "\n".join(index) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_text(collect(args.target), encoding="utf-8")
