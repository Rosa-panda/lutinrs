#!/usr/bin/env python3
"""Verify a built LutinRS callback APK. Never modify or install an APK."""
import argparse
from pathlib import Path
import re
import struct
import subprocess
import sys
import zipfile

MIB = 1024 * 1024
LIMIT_APK = 256 * MIB
LIMIT_LIBRARY = 128 * MIB
LIMIT_DEX = MIB
ELF = {
    "arm64-v8a": (2, 183),
    "armeabi-v7a": (1, 40),
    "x86": (1, 3),
    "x86_64": (2, 62),
}


def check_manifest(badging, package, minimum_api, abi):
    found_package = re.search(r"^package: name='([^']+)'", badging, re.M)
    found_api = re.search(r"^sdkVersion:'(\d+)'", badging, re.M)
    found_abis = re.search(r"^native-code:(.*)$", badging, re.M)
    if not found_package or found_package[1] != package:
        raise ValueError(f"manifest package is not {package}")
    if not found_api or int(found_api[1]) != minimum_api:
        raise ValueError(f"manifest minSdkVersion is not {minimum_api}")
    if not found_abis or abi not in re.findall(r"'([^']+)'", found_abis[1]):
        raise ValueError(f"aapt does not report the requested ABI {abi}")


def check_packaging(apk, abi, library, dex):
    if apk.stat().st_size > LIMIT_APK:
        raise ValueError("APK exceeds this smoke check's 256 MiB input limit")
    if len(dex) < 0x70 or len(dex) > LIMIT_DEX or not re.fullmatch(rb"dex\n[0-9]{3}\x00", dex[:8]):
        raise ValueError("callback input is not a supported standalone DEX image")
    if struct.unpack_from("<I", dex, 0x20)[0] != len(dex):
        raise ValueError("callback DEX header size differs from the input size")

    path = f"lib/{abi}/{library}"
    with zipfile.ZipFile(apk) as archive:
        # Check cardinality before getinfo/read, which otherwise select one
        # entry when a ZIP contains duplicate filenames.
        entries = [entry for entry in archive.infolist() if entry.filename == path]
        if len(entries) != 1:
            raise ValueError(f"APK must contain exactly one {path}; found {len(entries)}")
        entry = entries[0]
        if not (20 <= entry.file_size <= LIMIT_LIBRARY):
            raise ValueError(f"{path} has an unsupported uncompressed size")
        native = archive.read(entry)
    elf_class, machine = ELF[abi]
    if native[:4] != b"\x7fELF" or native[4:7] != bytes((elf_class, 1, 1)):
        raise ValueError(f"{path} is not a little-endian ELF of the expected class")
    if struct.unpack_from("<HH", native, 16) != (3, machine):
        raise ValueError(f"{path} is not an ELF shared object for {abi}")
    count = native.count(dex)
    if count != 1:
        raise ValueError(f"expected exactly one full callback DEX in {path}; found {count}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--package", required=True)
    parser.add_argument("--min-api", type=int, required=True)
    parser.add_argument("--abi", choices=ELF, required=True)
    parser.add_argument("--library", required=True, help="ELF filename, e.g. liblutinrs_runnable_demo.so")
    parser.add_argument("--dex", type=Path, required=True, help="exact callback.dex passed to include_bytes!")
    args = parser.parse_args()
    if not re.fullmatch(r"lib[A-Za-z0-9_]+\.so", args.library):
        parser.error("--library must be a single libNAME.so filename")
    if args.min_api <= 0:
        parser.error("--min-api must be positive")
    # Resolve paths before invoking tools so filenames cannot be interpreted
    # as options and identical commands work from outside the repository.
    sdk = args.build_tools.resolve()
    apk = args.apk.resolve()
    try:
        with args.dex.open("rb") as source:
            dex = source.read(LIMIT_DEX + 1)
        check_packaging(apk, args.abi, args.library, dex)
        badging = subprocess.run(
            [sdk / "aapt", "dump", "badging", apk],
            check=True, text=True, stdout=subprocess.PIPE, timeout=60,
        ).stdout
        check_manifest(badging, args.package, args.min_api, args.abi)
        subprocess.run([sdk / "apksigner", "verify", apk], check=True, timeout=60)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        print(f"Callback APK verification failed: {error}", file=sys.stderr)
        return 1
    print(f"Verified signature, {args.package}, min API {args.min_api}, {args.abi}, and one exact embedded callback DEX.")
    print("Packaging check only; this did not run Android or test its callback.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
