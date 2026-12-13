#!/usr/bin/env python3
"""Verify the four files from the exact clean main AppImage build; never run one."""

import argparse
import hashlib
import json
import re
import stat
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def hex_id(value, size):
    return isinstance(value, str) and re.fullmatch(rf"[0-9a-f]{{{size}}}", value) is not None


def member(directory, name, maximum):
    path = directory / name
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= maximum,
            f"Invalid candidate file: {name}")
    return path, info.st_size


def digests(path, *algorithms):
    hashes = [hashlib.new(algorithm) for algorithm in algorithms]
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            for digest in hashes:
                digest.update(chunk)
    return tuple(digest.hexdigest() for digest in hashes)


def verify(directory, version, commit, tree, recipe, snapshot, runtime, builder):
    require(re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version),
            "Invalid expected version")
    require(hex_id(commit, 40) and hex_id(tree, 40)
            and all(hex_id(value, 64) for value in (recipe, snapshot, runtime, builder.removeprefix("sha256:"))),
            "Invalid expected source or builder identity")
    require(not directory.is_symlink() and directory.is_dir(), "Invalid candidate directory")
    stem = f"Nexus-{version}-x86_64"
    image = stem + ".AppImage"
    sums = image + ".sha512sum"
    receipt = image + ".candidate.json"
    symbols = stem + ".symbols.gz"
    require({path.name for path in directory.iterdir()} == {image, sums, receipt, symbols},
            "Unexpected candidate file set")
    image_path, image_size = member(directory, image, 256 * 1024 * 1024)
    symbols_path, symbols_size = member(directory, symbols, 256 * 1024 * 1024)
    sums_path, _ = member(directory, sums, 512)
    receipt_path, _ = member(directory, receipt, 32 * 1024)
    record = json.loads(receipt_path.read_bytes())
    require(isinstance(record, dict), "Invalid build receipt")
    expected = {"schema": 1, "kind": "nexus-appimage-build", "version": version,
                "target": "linux-x86_64", "glibcBaseline": "2.36", "sourceCommit": commit,
                "sourceTree": tree, "builderRecipeSha256": recipe, "builderImageId": builder,
                "sourceSnapshotSha256": snapshot, "type2RuntimeSha256": runtime}
    require(all(record.get(key) == value for key, value in expected.items()),
            "Build receipt does not match the reviewed source, version and builder recipe")
    runtime_size = record.get("type2RuntimeSize")
    require(type(runtime_size) is int and 20 <= runtime_size <= 4 * 1024 * 1024,
            "Invalid AppImage runtime size")
    with image_path.open("rb") as stream:
        prefix = stream.read(runtime_size)
        squashfs_magic = stream.read(4)
    header = prefix[:20]
    require(header[:7] == b"\x7fELF\x02\x01\x01" and header[8:11] == b"AI\x02"
            and header[18:20] == b"\x3e\x00", "Expected a Linux x86-64 Type 2 AppImage")
    require(squashfs_magic == b"hsqs" and hashlib.sha256(prefix).hexdigest() == runtime,
            "The AppImage does not contain the pinned Type 2 runtime prefix")
    with symbols_path.open("rb") as stream:
        require(stream.read(3) == b"\x1f\x8b\x08", "Expected a gzip symbols file")
    sha256, sha512 = digests(image_path, "sha256", "sha512")
    require(sums_path.read_bytes() == f"{sha512}  {image}\n".encode("ascii"),
            "AppImage SHA-512 sidecar mismatch")
    require(record.get("appimage") == {"name": image, "size": image_size,
                                       "sha256": sha256, "sha512": sha512},
            "AppImage does not match the build receipt")
    (symbols_sha256,) = digests(symbols_path, "sha256")
    require(record.get("symbols") == {"name": symbols, "size": symbols_size,
                                       "sha256": symbols_sha256},
            "Symbols do not match the build receipt")
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--tree", required=True)
    parser.add_argument("--recipe-sha256", required=True)
    parser.add_argument("--snapshot-sha256", required=True)
    parser.add_argument("--runtime-sha256", required=True)
    parser.add_argument("--builder-id", required=True)
    args = parser.parse_args()
    try:
        record = verify(args.directory, args.version, args.commit, args.tree, args.recipe_sha256,
                        args.snapshot_sha256, args.runtime_sha256, args.builder_id)
    except (ValueError, OSError) as exc:
        parser.exit(1, f"Candidate rejected: {exc}\n")
    image = record["appimage"]
    symbols = record["symbols"]
    print(f"AppImage: `{image['name']}` ({image['size']} bytes)")
    print(f"\nAppImage SHA-256: `{image['sha256']}`")
    print(f"\nAppImage SHA-512: `{image['sha512']}`")
    print(f"\nSymbols SHA-256: `{symbols['sha256']}`")
    print(f"\nBuilder image ID: `{record['builderImageId']}`")
    print(f"\nSource snapshot SHA-256: `{record['sourceSnapshotSha256']}`")


if __name__ == "__main__":
    main()
