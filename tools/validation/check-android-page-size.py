#!/usr/bin/env python3
"""Validate 16 KiB load and APK alignment without modifying or running the APK."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

PAGE_SIZE = 16 * 1024
MAX_LIBRARY_SIZE = 128 * 1024 * 1024


def check_apk(readelf, zipalign, abi, apk):
    prefix = f"lib/{abi}/"
    subprocess.run([zipalign, "-c", "-P", "16", "4", apk], check=True, timeout=60)
    with tempfile.TemporaryDirectory() as temp, zipfile.ZipFile(apk) as archive:
        entries = [entry for entry in archive.infolist()
                   if entry.filename.startswith(prefix) and entry.filename.endswith(".so")]
        if not entries or len({entry.filename for entry in entries}) != len(entries):
            raise ValueError(f"{apk}: missing or duplicate {abi} libraries")
        local = Path(temp) / "probe.so"
        for entry in entries:
            if not 64 <= entry.file_size <= MAX_LIBRARY_SIZE:
                raise ValueError(f"{entry.filename}: unsupported shared object size")
            with archive.open(entry) as source, local.open("wb") as target:
                shutil.copyfileobj(source, target)
            headers = subprocess.run(
                [readelf, "--wide", "--program-headers", local], check=True,
                text=True, stdout=subprocess.PIPE, timeout=60,
            ).stdout
            loads = [fields for line in headers.splitlines()
                     if (fields := line.split()) and fields[0] == "LOAD"]
            if not loads:
                raise ValueError(f"{entry.filename}: no ELF LOAD segments")
            for fields in loads:
                if len(fields) < 7:
                    raise ValueError(f"{entry.filename}: invalid ELF LOAD record")
                offset, address, align = (int(fields[i], 16) for i in (1, 2, -1))
                if align < PAGE_SIZE or align & (align - 1) or (address - offset) % PAGE_SIZE:
                    raise ValueError(f"{entry.filename}: LOAD alignment {align:#x} incompatible with 16 KiB")
            print(f"{apk.name}: {entry.filename} ZIP and ELF LOAD alignment verified")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("readelf", type=Path)
    parser.add_argument("zipalign", type=Path)
    parser.add_argument("abi", choices=("arm64-v8a", "x86_64"))
    parser.add_argument("apk", type=Path, nargs="+")
    args = parser.parse_args()
    try:
        for apk in args.apk:
            # llvm-readelf is a multicall alias; preserving its basename
            # selects ELF-compatible output instead of llvm-readobj output.
            check_apk(args.readelf.absolute(), args.zipalign.absolute(), args.abi, apk.resolve())
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        parser.exit(1, f"APK page-size check failed: {error}\n")


if __name__ == "__main__":
    main()
