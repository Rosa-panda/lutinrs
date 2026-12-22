#!/usr/bin/env python3
"""Build an isolated observer or loopback-only socket probe APK; never install it."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile

from build_cloud_smoke_apk import LIBRARY, run
from check_callback_apk import LIMIT_APK, check_manifest

PACKAGE = "dev.lutinrs.networkprobe"
PROBE = "dev.lutinrs.runnable.NetworkDeliveryProbe"
PERMISSION = "android.permission.ACCESS_NETWORK_STATE"
SOCKET_PACKAGE = "dev.lutinrs.socketprobe"
SOCKET_PERMISSION = "android.permission.INTERNET"
MIN_API = 35
MANIFEST = f"""<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="{PACKAGE}">
    <uses-sdk android:minSdkVersion="{MIN_API}" android:targetSdkVersion="35"/>
    <uses-permission android:name="{PERMISSION}"/>
    <application android:extractNativeLibs="true" android:usesCleartextTraffic="false"/>
    <instrumentation android:name="{PROBE}" android:targetPackage="{PACKAGE}"/>
</manifest>
"""


def verify_manifest(tree, badging, abi, socket_routing=False):
    package = SOCKET_PACKAGE if socket_routing else PACKAGE
    permissions = [PERMISSION, SOCKET_PERMISSION] if socket_routing else [PERMISSION]
    check_manifest(badging, package, MIN_API, abi)
    if re.findall(r"(?m)^uses-permission[^\n]*name='([^']+)'", badging) != permissions:
        raise ValueError("network probe does not have the exact expected permission list")
    elements = re.findall(r"(?m)^ *E: ([^\s(]+)", tree)
    if elements != ["manifest", "uses-sdk"] + ["uses-permission"] * len(permissions) + ["application", "instrumentation"]:
        raise ValueError("network probe has unexpected manifest components")
    for attr, allowed in (("name", PROBE), ("targetPackage", package)):
        if not re.search(r'android:' + attr + r'[^=]*="' + re.escape(allowed) + r'"(?:\s|$)', tree):
            raise ValueError("expected exact self-target instrumentation")

def build(source, out, sdk, platform, abi, socket_routing=False):
    if out.exists():
        raise ValueError("refusing to overwrite a network probe APK")
    if source.stat().st_size > LIMIT_APK:
        raise ValueError("unexpected oversized source APK")
    run(sdk / "apksigner", "verify", source)
    with tempfile.TemporaryDirectory(prefix="lutinrs-network-probe-") as scratch:
        root = Path(scratch)
        manifest = root / "AndroidManifest.xml"
        manifest_text = MANIFEST
        if socket_routing:
            manifest_text = manifest_text.replace(PACKAGE, SOCKET_PACKAGE).replace(
                "    <application", f'    <uses-permission android:name="{SOCKET_PERMISSION}"/>\n    <application',
            )
        manifest.write_text(manifest_text, encoding="utf-8")
        fixture = root / "fixture"
        fixture.mkdir()
        java_source = Path(__file__).with_name("art") / "NetworkDeliveryProbe.java"
        run("javac", "-source", "8", "-target", "8", "-bootclasspath", platform,
            "-d", fixture, java_source)
        compiled = fixture / Path(*PROBE.split(".")).with_suffix(".class")
        run(sdk / "d8", "--min-api", str(MIN_API), "--lib", platform, "--output", fixture, compiled)
        unsigned = root / "unaligned.apk"
        run(sdk / "aapt", "package", "-f", "-M", manifest, "-I", platform, "-F", unsigned)
        path = f"lib/{abi}/{LIBRARY}"
        with zipfile.ZipFile(source) as orig, zipfile.ZipFile(unsigned, "a") as apk:
            libs = [entry for entry in orig.infolist() if entry.filename.startswith("lib/") and not entry.is_dir()]
            if len(libs) != 1 or libs[0].filename != path or libs[0].file_size > LIMIT_APK:
                raise ValueError("probe source must contain exactly the expected demo library")
            apk.writestr(path, orig.read(libs[0]), compress_type=zipfile.ZIP_STORED)
            apk.write(fixture / "classes.dex", "classes.dex", compress_type=zipfile.ZIP_STORED)
        aligned = root / "aligned.apk"
        run(sdk / "zipalign", "-P", "16", "-f", "4", unsigned, aligned)
        key = root / "fixture.jks"
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "androiddebugkey", "-dname", "CN=LutinRS Network Probe",
            "-keyalg", "RSA", "-keysize", "2048", "-validity", "365", "-storetype", "JKS")
        signed = root / "signed.apk"
        run(sdk / "apksigner", "sign", "--ks", key, "--ks-key-alias", "androiddebugkey",
            "--ks-pass", "pass:android", "--key-pass", "pass:android", "--out", signed, aligned)
        run(sdk / "apksigner", "verify", signed)
        run(sdk / "zipalign", "-c", "-P", "16", "4", signed)
        tree = run(sdk / "aapt", "dump", "xmltree", signed, "AndroidManifest.xml", capture=True)
        badging = run(sdk / "aapt", "dump", "badging", signed, capture=True)
        verify_manifest(tree, badging, abi, socket_routing)
        if signed.stat().st_size > LIMIT_APK:
            raise ValueError("network probe APK exceeds the input limit")
        with signed.open("rb") as src, out.open("xb") as dest:
            try:
                shutil.copyfileobj(src, dest)
            except OSError:
                dest.close()
                out.unlink(missing_ok=True)
                raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source-apk", "output", "build-tools", "android-jar"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--abi", required=True, choices=("arm64-v8a", "x86_64"))
    parser.add_argument("--socket-routing", action="store_true")
    options = parser.parse_args()
    try:
        build(options.source_apk.resolve(), options.output.absolute(), options.build_tools.resolve(),
              options.android_jar.resolve(), options.abi, options.socket_routing)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        parser.exit(1, f"Network probe packaging failed: {error}\n")
    print("Verified exact isolated network probe manifest and APK signature (not installed)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
