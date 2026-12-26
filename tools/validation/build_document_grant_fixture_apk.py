#!/usr/bin/env python3
"""Build a private fixed-data provider APK for disposable cross-UID checks."""
import argparse
from pathlib import Path
import re
import shutil
import tempfile
import zipfile

from build_cloud_smoke_apk import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--android-jar", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    fixture = parser.add_mutually_exclusive_group()
    fixture.add_argument("--picker", action="store_true", help="build the separate DocumentsUI fixture")
    fixture.add_argument("--photo-owner", action="store_true", help="build the fixed-image owner fixture")
    args = parser.parse_args()
    sdk = args.build_tools.resolve()
    platform = args.android_jar.resolve()
    fixture_name = "document-grant-provider"
    if args.picker:
        fixture_name = "document-picker-provider"
    elif args.photo_owner:
        fixture_name = "photo-reselection-owner"
    src = Path(__file__).resolve().with_name("art") / fixture_name
    if args.output.exists():
        parser.error("refusing to overwrite a fixture APK")
    with tempfile.TemporaryDirectory(prefix="lutinrs-doc-grant-") as directory:
        root = Path(directory)
        compiled = root / "classes"
        compiled.mkdir()
        sources = [src / "OfferActivity.java", src / "SyntheticDocumentProvider.java", src / "GifReceiverActivity.java",
                   src / "SyntheticDocumentTreeProvider.java"]
        if args.picker:
            sources = [src / "PickerTreeProvider.java"]
        elif args.photo_owner:
            sources = [src / "PhotoOwnerActivity.java"]
        run("javac", "-source", "8", "-target", "8", "-bootclasspath", platform,
            "-d", compiled, *sources)
        run(sdk / "d8", "--min-api", "35", "--lib", platform, "--output", root,
            *sorted(compiled.rglob("*.class")))
        unsigned = root / "unsigned.apk"
        run(sdk / "aapt", "package", "-f", "-M", src / "AndroidManifest.xml",
            "-I", platform, "-F", unsigned)
        with zipfile.ZipFile(unsigned, "a") as result:
            result.write(root / "classes.dex", "classes.dex", compress_type=zipfile.ZIP_STORED)
        aligned = root / "aligned.apk"
        run(sdk / "zipalign", "-f", "4", unsigned, aligned)
        key = root / "disposable.jks"
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "fixture", "-dname",
            "CN=LutinRS Disposable Grant Provider", "-keyalg", "RSA",
            "-keysize", "2048", "-validity", "30", "-storetype", "JKS")
        signed = root / "signed.apk"
        run(sdk / "apksigner", "sign", "--ks", key, "--ks-key-alias", "fixture",
            "--ks-pass", "pass:android", "--key-pass", "pass:android", "--out", signed, aligned)
        run(sdk / "apksigner", "verify", signed)
        tree = run(sdk / "aapt", "dump", "xmltree", signed, "AndroidManifest.xml", capture=True)
        badging = run(sdk / "aapt", "dump", "badging", signed, capture=True)
        package = "dev.lutinrs.document.picker" if args.picker else "dev.lutinrs.document.fixture"
        if args.photo_owner:
            package = "dev.lutinrs.photo.fixture"
        if f"package: name='{package}'" not in badging or re.search(r"(?m)^uses-permission", badging):
            raise ValueError("fixture APK package or permission mismatch")
        providers = re.findall(r"(?m)^ *E: provider[^\n]*\n((?: +A:[^\n]*\n)*)", tree)
        authorities = re.compile(r'android:authorities[^=]*="([^"]+)"')
        by_authority = {}
        for record in providers:
            match = authorities.search(record)
            if match is None or match[1] in by_authority:
                raise ValueError("unrecognized or duplicate fixture provider")
            by_authority[match[1]] = record
        expected = {
            "dev.lutinrs.document.fixture.provider": (
                r'android:exported[^=]*=\(type 0x12\)0x0(?:\s|$)',
            ),
            "dev.lutinrs.document.fixture.tree": (
                r'android:exported[^=]*=\(type 0x12\)0xffffffff(?:\s|$)',
                r'android:permission[^=]*="android\.permission\.MANAGE_DOCUMENTS"',
            ),
        }
        if args.picker:
            expected = {"dev.lutinrs.document.picker.tree": expected["dev.lutinrs.document.fixture.tree"]}
        if args.photo_owner:
            expected = {}
            activities = re.findall(r"(?m)^ *E: activity[^\n]*\n((?: +A:[^\n]*\n)*)", tree)
            if (len(activities) != 1 or
                not re.search(r'android:name[^=]*="\.PhotoOwnerActivity"', activities[0]) or
                not re.search(r'android:exported[^=]*=\(type 0x12\)0xffffffff(?:\s|$)', activities[0]) or
                re.search(r"(?m)^ *E: (?:intent-filter|receiver|service|instrumentation)\b", tree)):
                raise ValueError("photo owner must expose only the explicit fixture Activity")
        if by_authority.keys() != expected.keys() or not all(
            all(re.search(pattern, by_authority[authority]) for pattern in patterns)
            and re.search(r'android:grantUriPermissions[^=]*=\(type 0x12\)0xffffffff(?:\s|$)',
                          by_authority[authority])
            for authority, patterns in expected.items()
        ):
            raise ValueError("fixture provider authorities, export gates, or URI grants mismatch")
        with signed.open("rb") as source, args.output.open("xb") as output:
            shutil.copyfileobj(source, output)


if __name__ == "__main__":
    main()
