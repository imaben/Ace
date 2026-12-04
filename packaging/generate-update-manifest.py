#!/usr/bin/env python3
"""Build latest.json for an Ace GitHub Release."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from urllib.parse import quote


PLATFORM_SUFFIXES = {
    "windows-x86_64": ("x64-setup.exe", "x86_64-setup.exe", "windows-x64.exe"),
    "darwin-aarch64": (".app.tar.gz", "aarch64.app.tar.gz", "arm64.app.tar.gz"),
    "linux-x86_64": (".AppImage", "amd64.AppImage", "x86_64.AppImage"),
}


def read_signature(path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    if "trusted comment:" not in text:
        raise SystemExit(f"signature file is not a minisign signature: {path}")
    return text


def pick_asset(files: list[Path], suffixes: tuple[str, ...]) -> Path | None:
    for path in files:
        name = path.name
        if name.endswith(".minisig") or name in {"latest.json", "SHA256SUMS.txt", "LICENSE", "NOTICE"}:
            continue
        lower = name.lower()
        if any(lower.endswith(s.lower()) for s in suffixes):
            return path
    return None


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--repo", default="imaben/Ace")
    parser.add_argument("--asset-dir", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--pub-date")
    args = parser.parse_args()

    files = [p for p in args.asset_dir.iterdir() if p.is_file()]
    platforms = {}
    for platform, suffixes in PLATFORM_SUFFIXES.items():
        asset = pick_asset(files, suffixes)
        if asset is None:
            continue
        sig = asset.with_name(asset.name + ".minisig")
        if not sig.exists():
            raise SystemExit(f"missing signature for {asset.name}: expected {sig.name}")
        url = (
            f"https://github.com/{args.repo}/releases/download/"
            f"{quote(args.tag)}/{quote(asset.name)}"
        )
        platforms[platform] = {"url": url, "signature": read_signature(sig)}

    if not platforms:
        raise SystemExit(f"no signed platform artifacts found in {args.asset_dir}")

    manifest = {
        "version": args.version.lstrip("v"),
        "notes": f"https://github.com/{args.repo}/releases/tag/{args.tag}",
        "pub_date": args.pub_date,
        "platforms": platforms,
    }
    if not args.pub_date:
        manifest.pop("pub_date")
    args.output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {args.output} with platforms: {', '.join(platforms)}")


if __name__ == "__main__":
    main()
