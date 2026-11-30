#!/usr/bin/env python3
"""Fetch the pinned XlsxWriter XLSX comparison workbooks into a new directory."""

import argparse
import hashlib
import shutil
import tarfile
import tempfile
from pathlib import Path, PurePosixPath
from urllib.request import urlopen


# XlsxWriter comparison workbooks, used unmodified under BSD-2-Clause.
REVISION = "e09050952c4abbae5250b8114282b1bb0c4b47c2"
SOURCE = f"https://github.com/jmcnamara/XlsxWriter/tree/{REVISION}"
ARCHIVE = f"https://codeload.github.com/jmcnamara/XlsxWriter/tar.gz/{REVISION}"
WORKBOOKS = PurePosixPath("xlsxwriter/test/comparison/xlsx_files")
EXPECTED_FILES = 1034
MANIFEST_SHA256 = "a606226b650595769212f8bd2bdbd4f8a90a9d848c6ce2f43a45fc6cfa90e4a2"
LICENSE_SHA256 = "79cd3a88b65ecd9996f4bbfb7f3adf0a75df366aa1d3bbb7fe150b9e43d5b4c7"


def extract(archive, destination):
    """Copy flat workbook files and the upstream license without extracting other paths."""
    prefix = PurePosixPath(f"XlsxWriter-{REVISION}")
    with tarfile.open(fileobj=archive, mode="r:gz") as upstream:
        files = []
        license_file = None
        for member in upstream:
            path = PurePosixPath(member.name)
            if path.is_relative_to(prefix) and member.isfile():
                relative = path.relative_to(prefix)
                if relative == PurePosixPath("LICENSE.txt"):
                    license_file = member
                elif relative.parent == WORKBOOKS and relative.suffix.lower() == ".xlsx":
                    files.append((relative.name, member))

        if len(files) != EXPECTED_FILES or len({name for name, _ in files}) != EXPECTED_FILES:
            raise ValueError(f"expected {EXPECTED_FILES} distinct workbook names")
        if license_file is None:
            raise ValueError("missing XlsxWriter license")
        license_bytes = upstream.extractfile(license_file).read()
        if hashlib.sha256(license_bytes).hexdigest() != LICENSE_SHA256:
            raise ValueError("license differs from the pinned revision")

        with tempfile.TemporaryDirectory(dir=destination.parent) as staging:
            corpus = Path(staging) / "corpus"
            corpus.mkdir()
            (corpus / "LICENSE.txt").write_bytes(license_bytes)
            (corpus / "SOURCE.txt").write_text(
                f"{SOURCE}\n{WORKBOOKS}\nBSD-2-Clause\n", encoding="utf-8"
            )
            hashes = []
            for name, member in sorted(files):
                data = upstream.extractfile(member).read()
                (corpus / name).write_bytes(data)
                hashes.append(f"{hashlib.sha256(data).hexdigest()}  {name}\n")
            manifest = "".join(hashes).encode("utf-8")
            if hashlib.sha256(manifest).hexdigest() != MANIFEST_SHA256:
                raise ValueError("workbook contents differ from the pinned corpus")
            (corpus / "SHA256SUMS").write_bytes(manifest)
            corpus.rename(destination)


def main():
    """Fetch from upstream or reuse an already downloaded copy of its archive."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--archive", type=Path)
    args = parser.parse_args()
    if args.destination.exists():
        parser.error(f"destination already exists: {args.destination}")
    if args.archive:
        with args.archive.open("rb") as archive:
            extract(archive, args.destination)
    else:
        with tempfile.TemporaryFile() as archive:
            with urlopen(ARCHIVE, timeout=60) as response:
                shutil.copyfileobj(response, archive)
            archive.seek(0)
            extract(archive, args.destination)
    print(f"Prepared {EXPECTED_FILES} XLSX fixtures in {args.destination}")


if __name__ == "__main__":
    main()
