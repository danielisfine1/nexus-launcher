#!/usr/bin/env python3
"""Materialize the pinned public backend under a disposable source-test profile."""

import hashlib
import json
import os
import sys
import tarfile
from pathlib import Path

TAG = "nexus-backend-v0.2.21"
NAME = "nexus-backend-0.2.21-linux-x86_64"
MANIFEST_SHA = "abba43eaf087ca73dd4ec43cf67f0425de6ee5debaa5eb24dff79994bd67706b"
ARCHIVE_SHA = "2f5965c6e19758c786cdc3e7d13604922b8e460b4ed6868ee2369a54be731fa0"
FILES = ("xodus-cli", "xodus-service", "LICENSE")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def prepare(downloads, profiles):
    manifest_path = downloads / f"{NAME}.manifest.json"
    archive_path = downloads / f"{NAME}.tar.xz"
    require(manifest_path.stat().st_size == 1043 and archive_path.stat().st_size == 11266720,
            "Public fixture size differs from the pin")
    manifest_bytes = manifest_path.read_bytes()
    require(hashlib.sha256(manifest_bytes).hexdigest() == MANIFEST_SHA, "Unpinned backend manifest")
    manifest = json.loads(manifest_bytes)
    require(manifest["schema"] == 2 and manifest["version"] == "0.2.21"
            and manifest["minimumLauncher"] == "0.6.0" and manifest["sdkBaseVersion"] == "0.2.15"
            and manifest["credentialFormat"] == "nexus-portable-v1"
            and manifest["authUi"] == "external-stdio-v1" and manifest["accountStatus"] == "read-only-stdio-v1"
            and manifest["archive"] == archive_path.name and set(manifest["files"]) == set(FILES),
            "Unexpected public fixture contract")
    with archive_path.open("rb") as archive:
        require(hashlib.file_digest(archive, "sha256").hexdigest() == ARCHIVE_SHA, "Unpinned backend archive")
        archive.seek(0)
        require(hashlib.file_digest(archive, "sha512").hexdigest() == manifest["archiveSha512"],
                "Backend fixture SHA-512 does not match the manifest")
        archive.seek(0)
        with tarfile.open(fileobj=archive, mode="r:xz") as payload:
            rows = payload.getmembers()
            require(len(rows) == 4 and {row.name for row in rows} == {NAME, *(f"{NAME}/{name}" for name in FILES)},
                    "Unexpected backend archive members")
            require(payload.getmember(NAME).isdir(), "Invalid backend archive root")
            buffers = []
            for name in FILES:
                row = payload.getmember(f"{NAME}/{name}")
                require(row.isfile() and 0 < row.size <= 64 * 1024 * 1024, f"Invalid backend fixture member: {name}")
                with payload.extractfile(row) as stream:
                    data = stream.read()
                require(len(data) == row.size and hashlib.sha256(data).hexdigest() == manifest["files"][name],
                        f"Backend fixture member failed verification: {name}")
                buffers.append(data)

    profile = profiles / "ci-public-backend"
    profile.mkdir(mode=0o700)
    package_id = hashlib.sha256(f"{TAG}:{MANIFEST_SHA}:{ARCHIVE_SHA}".encode("ascii")).hexdigest()
    package = profile / "service" / "nexus-backends" / package_id
    package.mkdir(mode=0o700, parents=True)
    for (name, data) in zip(FILES, buffers, strict=True):
        with (package / name).open("xb") as out:
            out.write(data)
        (package / name).chmod(0o400 if name == "LICENSE" else 0o500)
    (package / "receipt.json").write_text(json.dumps({
        "schema": 1, "id": package_id, "version": manifest["version"], "sdk": manifest["sdkBaseVersion"],
        "minimum": manifest["minimumLauncher"], "hashes": [manifest["files"][name] for name in FILES],
    }), encoding="ascii")
    (package.parent / "current.json").write_text(json.dumps({
        "schema": 1, "active": package_id, "previous": None,
    }), encoding="ascii")


if __name__ == "__main__":
    os.umask(0o077)
    if len(sys.argv) != 3:
        sys.exit("usage: prepare-source-test-backend.py DOWNLOADS PROFILES")
    prepare(Path(sys.argv[1]), Path(sys.argv[2]))
