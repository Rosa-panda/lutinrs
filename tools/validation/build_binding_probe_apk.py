#!/usr/bin/env python3
"""Prepare isolated Telecom preflight and private app binding tests; never installs it."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile
import xml.etree.ElementTree as ET

from build_cloud_smoke_apk import check_inert_overlay, run, LIBRARY
from check_callback_apk import check_manifest, LIMIT_APK

PACKAGE = "dev.lutinrs.bindingprobe"
SERVICE = f"{PACKAGE}.InertConnectionService"
PRIVATE_SERVICE = f"{PACKAGE}.InertPrivateService"
NULL_SERVICE = f"{PACKAGE}.InertNullService"
RUST_SERVICE = f"{PACKAGE}.RustPrivateService"
PROBE = "dev.lutinrs.runnable.TelecomBindingProbe"
OWN_CALLS = "android.permission.MANAGE_OWN_CALLS"
BIND_TELECOM = "android.permission.BIND_TELECOM_CONNECTION_SERVICE"
JOB_SERVICE = f"{PROBE}$InertJobService"
BIND_JOB = "android.permission.BIND_JOB_SERVICE"
ANDROID = "http://schemas.android.com/apk/res/android"


def probe_class_files(compiled):
    # javac only saw our three explicit fixture sources. Include every
    # nested probe class it emitted, including anonymous Runnable helpers.
    return [compiled, *sorted(compiled.parent.glob(f"{compiled.stem}$*.class"))]

def manifest_from_overlay(overlay, output):
    check_inert_overlay(overlay, PACKAGE, SERVICE)
    ET.register_namespace("android", ANDROID)
    root = ET.parse(overlay).getroot()
    attr = lambda name: f"{{{ANDROID}}}{name}"
    app = root.find("application")
    app.attrib.update({attr("extractNativeLibs"): "true", attr("usesCleartextTraffic"): "false"})
    for name in (PRIVATE_SERVICE, NULL_SERVICE, RUST_SERVICE):
        ET.SubElement(app, "service", {attr("name"): name, attr("exported"): "false"})
    ET.SubElement(app, "service", {attr("name"): JOB_SERVICE, attr("exported"): "false",
                                   attr("permission"): BIND_JOB})
    version = ET.Element("uses-sdk", {attr("minSdkVersion"): "34", attr("targetSdkVersion"): "35"})
    permission = ET.Element("uses-permission", {attr("name"): OWN_CALLS})
    root.insert(0, version)
    root.insert(1, permission)
    ET.SubElement(root, "instrumentation", {attr("name"): PROBE, attr("targetPackage"): PACKAGE})
    ET.ElementTree(root).write(output, encoding="utf-8", xml_declaration=True)


def verify_manifest(tree, badging, abi):
    check_manifest(badging, PACKAGE, 34, abi)
    if re.findall(r"(?m)^uses-permission[^\n]*name='([^']+)'", badging) != [OWN_CALLS]:
        raise ValueError("binding probe must declare only MANAGE_OWN_CALLS")
    node = r"(?m)^ *E: {kind}(?:[ \t][^\n]*)?\n((?: +A:[^\n]*\n)*)"
    services = re.findall(node.format(kind="service"), tree)
    instruments = re.findall(node.format(kind="instrumentation"), tree)
    def has_attribute(block, name, value):
        return bool(re.search(r'android:' + name + r'[^=]*="' + re.escape(value) + r'"(?:\s|$)', block))
    protected = [block for block in services if has_attribute(block, "name", SERVICE)]
    if (len(services) != 5 or len(protected) != 1
            or not has_attribute(protected[0], "permission", BIND_TELECOM)
            or not re.search(r"android:exported[^=]*=\(type 0x12\)0xffffffff(?:\s|$)", protected[0])
            or not has_attribute(tree, "name", "android.telecom.ConnectionService")):
        raise ValueError("binding probe lacks the exact protected service")
    for name in (PRIVATE_SERVICE, NULL_SERVICE, RUST_SERVICE):
        private = [block for block in services if has_attribute(block, "name", name)]
        if (len(private) != 1
                or not re.search(r"android:exported[^=]*=\(type 0x12\)0x0(?:\s|$)", private[0])
                or "android:permission" in private[0]):
            raise ValueError("binding probe lacks an exact non-exported fixture service")
    job = [block for block in services if has_attribute(block, "name", JOB_SERVICE)]
    if (len(job) != 1 or not has_attribute(job[0], "permission", BIND_JOB)
            or not re.search(r"android:exported[^=]*=\(type 0x12\)0x0(?:\s|$)", job[0])):
        raise ValueError("binding probe lacks the exact protected job fixture")
    if (len(instruments) != 1 or not has_attribute(instruments[0], "name", PROBE)
            or not has_attribute(instruments[0], "targetPackage", PACKAGE)):
        raise ValueError("binding probe lacks exact self-target instrumentation")
    if re.search(r"(?m)^ *E: (?:activity|activity-alias|receiver|provider)(?:\s|$)", tree):
        raise ValueError("binding probe must not have another declared component")


def build(source, out, cli, sdk, platform, abi):
    if out.exists():
        raise ValueError("refusing to overwrite the binding probe APK")
    if source.stat().st_size > LIMIT_APK:
        raise ValueError("unexpected oversized source APK")
    run(sdk / "apksigner", "verify", source)
    with tempfile.TemporaryDirectory(prefix="lutinrs-binding-probe-") as scratch:
        root = Path(scratch)
        overlay = root / "binding"
        run(cli, "telecom-binding", "--package-id", PACKAGE, "--service-class", SERVICE,
            "--output", overlay)
        private_component = root / "private-component"
        run(cli, "private-service-component", "--package-id", PACKAGE, "--service-class", RUST_SERVICE,
            "--library", "lutinrs_runnable_demo", "--binding-lifecycle", "--output", private_component)
        manifest = root / "AndroidManifest.xml"
        manifest_from_overlay(overlay / "AndroidManifest.telecom.xml", manifest)
        sources = root / "fixture"
        sources.mkdir()
        java_source = Path(__file__).with_name("art") / "TelecomBindingProbe.java"
        run("javac", "-source", "8", "-target", "8", "-bootclasspath", platform,
            "-d", sources, java_source, java_source.with_name("InertPrivateService.java"),
            java_source.with_name("InertNullService.java"))
        compiled = sources / Path(*PROBE.split(".")).with_suffix(".class")
        private = sources / Path(*PRIVATE_SERVICE.split(".")).with_suffix(".class")
        null = sources / Path(*NULL_SERVICE.split(".")).with_suffix(".class")
        run(sdk / "d8", "--min-api", "34", "--lib", platform, "--output", sources,
            *probe_class_files(compiled), private, null)
        unsigned = root / "unaligned.apk"
        run(sdk / "aapt", "package", "-f", "-M", manifest, "-I", platform, "-F", unsigned)
        path = f"lib/{abi}/{LIBRARY}"
        with zipfile.ZipFile(source) as orig, zipfile.ZipFile(unsigned, "a") as apk:
            libs = [i for i in orig.infolist() if i.filename.startswith("lib/") and not i.is_dir()]
            if len(libs) != 1 or libs[0].filename != path or libs[0].file_size > LIMIT_APK:
                raise ValueError("binding probe source must contain the expected demo library")
            apk.writestr(path, orig.read(libs[0]), compress_type=zipfile.ZIP_STORED)
            apk.write(sources / "classes.dex", "classes.dex", compress_type=zipfile.ZIP_STORED)
            apk.write(overlay / "telecom-binding.dex", "classes2.dex", compress_type=zipfile.ZIP_STORED)
            apk.write(private_component / "private-service.dex", "classes3.dex", compress_type=zipfile.ZIP_STORED)
        aligned = root / "aligned.apk"
        run(sdk / "zipalign", "-P", "16", "-f", "4", unsigned, aligned)
        key = root / "fixture.jks"
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "androiddebugkey", "-dname", "CN=LutinRS Binding Probe",
            "-keyalg", "RSA", "-keysize", "2048", "-validity", "365", "-storetype", "JKS")
        signed = root / "signed.apk"
        run(sdk / "apksigner", "sign", "--ks", key, "--ks-key-alias", "androiddebugkey",
            "--ks-pass", "pass:android", "--key-pass", "pass:android", "--out", signed, aligned)
        run(sdk / "apksigner", "verify", signed)
        run(sdk / "zipalign", "-c", "-P", "16", "4", signed)
        tree = run(sdk / "aapt", "dump", "xmltree", signed, "AndroidManifest.xml", capture=True)
        badging = run(sdk / "aapt", "dump", "badging", signed, capture=True)
        verify_manifest(tree, badging, abi)
        if signed.stat().st_size > LIMIT_APK:
            raise ValueError("binding probe APK exceeds the input limit")
        with signed.open("rb") as src, out.open("xb") as dest:
            try:
                shutil.copyfileobj(src, dest)
            except OSError:
                dest.close()
                out.unlink(missing_ok=True)
                raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("source-apk", "output", "lutinrs", "build-tools", "android-jar"):
        parser.add_argument(f"--{option}", type=Path, required=True)
    parser.add_argument("--abi", required=True, choices=("arm64-v8a", "x86_64"))
    args = parser.parse_args()
    try:
        build(args.source_apk.resolve(), args.output.absolute(), args.lutinrs.resolve(),
              args.build_tools.resolve(), args.android_jar.resolve(), args.abi)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        parser.exit(1, f"Binding probe packaging failed: {error}\n")
    print("Verified isolated protected binding probe APK (not installed)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
