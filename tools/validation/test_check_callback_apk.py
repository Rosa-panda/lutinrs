"""Pure host-side fixtures for packaging invariants (not signed APKs)."""
from pathlib import Path
import struct
import tempfile
import unittest
import warnings
import zipfile

from check_callback_apk import check_manifest, check_packaging


ABI = "arm64-v8a"
LIBRARY = "libtest_callback.so"
NATIVE = f"lib/{ABI}/{LIBRARY}"
BADGING = "package: name='dev.lutinrs.fixture' versionCode='1'\nsdkVersion:'26'\nnative-code: 'arm64-v8a'\n"


def fixture_dex():
    dex = bytearray(0x70)
    dex[:8] = b"dex\n035\x00"
    struct.pack_into("<I", dex, 0x20, len(dex))
    return bytes(dex)


def elf(payload, machine=183):
    header = bytearray(64)
    header[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HH", header, 16, 3, machine)
    return bytes(header) + payload


class PackageTests(unittest.TestCase):
    def check_zip(self, entries, dex):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "fixture.apk"
            with warnings.catch_warnings():
                warnings.filterwarnings("ignore", message="Duplicate name:")
                with zipfile.ZipFile(path, "w") as archive:
                    for name, payload in entries:
                        archive.writestr(name, payload)
            check_packaging(path, ABI, LIBRARY, dex)

    def test_exact_dex_in_expected_elf(self):
        dex = fixture_dex()
        self.check_zip([(NATIVE, elf(dex))], dex)

    def test_missing_and_duplicate_library_are_rejected(self):
        dex = fixture_dex()
        with self.assertRaisesRegex(ValueError, "exactly one"):
            self.check_zip([], dex)
        with self.assertRaisesRegex(ValueError, "exactly one"):
            self.check_zip([(NATIVE, elf(dex)), (NATIVE, elf(dex))], dex)

    def test_wrong_elf_and_dex_are_rejected(self):
        dex = fixture_dex()
        with self.assertRaisesRegex(ValueError, "not an ELF shared object"):
            self.check_zip([(NATIVE, elf(dex, machine=62))], dex)
        with self.assertRaisesRegex(ValueError, "found 0"):
            self.check_zip([(NATIVE, elf(dex[:-1] + b"\xff"))], dex)
        with self.assertRaisesRegex(ValueError, "found 2"):
            self.check_zip([(NATIVE, elf(dex + dex))], dex)

    def test_malformed_expected_dex_is_rejected(self):
        dex = fixture_dex()
        with self.assertRaisesRegex(ValueError, "header size"):
            self.check_zip([(NATIVE, elf(dex + b"x"))], dex + b"x")

    def test_manifest_contract(self):
        check_manifest(BADGING, "dev.lutinrs.fixture", 26, ABI)
        for text in (BADGING.replace("fixture", "other"), BADGING.replace("26", "27"), BADGING.replace(ABI, "x86")):
            with self.subTest(text=text), self.assertRaises(ValueError):
                check_manifest(text, "dev.lutinrs.fixture", 26, ABI)


if __name__ == "__main__":
    unittest.main()
