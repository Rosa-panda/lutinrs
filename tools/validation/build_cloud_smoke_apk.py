#!/usr/bin/env python3
"""Build a disposable cloud-test launcher for the in-tree LutinRS demo only."""
import argparse
import base64
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
import xml.etree.ElementTree as ET

from check_callback_apk import check_manifest, check_packaging, LIMIT_APK, LIMIT_DEX

PACKAGE = "dev.lutinrs.runnable"
LIBRARY = "liblutinrs_runnable_demo.so"
ASSET = "assets/lutinrs-smoke.txt"
STORED_ASSET = "assets/lutinrs-smoke-stored.bin"
STORED_MP4 = "assets/lutinrs-silent-stored.mp4"
DEFLATED_MP4 = "assets/lutinrs-silent-deflated.mp4"
STORED_PNG = "assets/lutinrs-rgba-stored.png"
DEFLATED_PNG = "assets/lutinrs-rgba-deflated.png"
CLASS = f"{PACKAGE}.CloudActivity"
RECEIVER = f"{PACKAGE}.CloudReceiver"
VOIP_INSTRUMENTATION = f"{PACKAGE}.VoipEndpointsInstrumentation"
VOIP_INERT_SERVICE = f"{PACKAGE}.InertTelecomBindingService"
DOCUMENT_PROVIDER = f"{PACKAGE}.DocumentSaveFixtureProvider"
DOCUMENT_GRANT_CLIENT = f"{PACKAGE}.DocumentGrantClientFixture"
AUDIO_FOCUS_CLIENT = f"{PACKAGE}.AudioFocusFixtureActivity"
PERMISSION_CLIENT = f"{PACKAGE}.CloudPermissionActivity"
DOCUMENT_AUTHORITY = f"{PACKAGE}.fixture.save"
CLIPBOARD_PROVIDER = f"{PACKAGE}.ClipboardUriFixtureProvider"
CLIPBOARD_AUTHORITY = f"{PACKAGE}.fixture.clipboard"
CLIPBOARD_PATH = "/one-synthetic-uri"
POST_NOTIFICATIONS_PERMISSION = "android.permission.POST_NOTIFICATIONS"
PHOTO_PERMISSIONS = (
    "android.permission.READ_MEDIA_IMAGES",
    "android.permission.READ_MEDIA_VISUAL_USER_SELECTED",
)
MANIFEST = f'''<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="{PACKAGE}" android:versionCode="1" android:versionName="1">
    <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35" />
    <!--notification-fixture-permission-->
    <!--grant-fixture-queries-->
    <application android:label="LutinRS Cloud Smoke" android:hasCode="true"
        android:extractNativeLibs="true" android:usesCleartextTraffic="false">
        <profileable android:shell="true" />
        <activity android:name="{CLASS}" android:exported="true">
            <meta-data android:name="android.app.lib_name" android:value="lutinrs_runnable_demo" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
        <receiver android:name="{RECEIVER}" android:exported="false" />
        <!--private-provider-fixture-->
        <!--private-document-grant-client-->
    </application>
    <!--instrumentation-fixtures-->
</manifest>
'''


def run(*args, capture=False):
    return subprocess.run(args, check=True, text=True, timeout=120,
                          stdout=subprocess.PIPE if capture else None).stdout


def check_receiver_manifest(tree, badging, notification_art=False, photo_art=False):
    receivers = re.findall(r"(?m)^ *E: receiver[^\n]*\n((?: +A:[^\n]*\n)*)", tree)
    expected_name = re.compile(r'android:name[^=]*="' + re.escape(RECEIVER) + r'"(?:\s|$)')
    if (len(receivers) != 1
            or not expected_name.search(receivers[0])
            or not re.search(r"android:exported[^=]*=\(type 0x12\)0x0(?:\s|$)", receivers[0])):
        raise ValueError("signed APK does not declare exactly one non-exported test receiver")
    permission_rows = [line for line in badging.splitlines() if line.startswith("uses-permission")]
    names = [re.match(r"^uses-permission: name='([^']+)'(?:\s|$)", row) for row in permission_rows]
    allowed = [POST_NOTIFICATIONS_PERMISSION] if notification_art else []
    if photo_art:
        allowed.extend(PHOTO_PERMISSIONS)
    if any(match is None for match in names) or sorted(match[1] for match in names) != sorted(allowed):
        raise ValueError("unexpected permission scope in disposable smoke APK")


def check_document_provider(tree, expected, clipboard=False):
    elements = list(re.finditer(r"(?m)^( *)E: ([^\s(]+)[^\n]*$", tree))
    providers = []
    for i, element in enumerate(elements):
        if element[2] != "provider":
            continue
        # Include descendants but stop at the next sibling or parent-level element.
        end = next((item.start() for item in elements[i + 1:]
                    if len(item[1]) <= len(element[1])), len(tree))
        providers.append(tree[element.end():end])
    if not expected and not providers:
        return
    if not expected or len(providers) != 1 + int(clipboard):
        raise ValueError("unexpected document fixture provider")

    def check(scope, name, authority, path=None):
        attributes = scope.split("E:", 1)[0]
        for key, value in (("name", name), ("authorities", authority)):
            pattern = rf'android:{key}[^=]*="{re.escape(value)}"(?:\s|$)'
            if not re.search(pattern, attributes):
                raise ValueError(f"incorrect test provider {key}")
        for flag in ("exported", "grantUriPermissions"):
            if not re.search(rf"android:{flag}[^=]*=\(type 0x12\)0x0(?:\s|$)", attributes):
                raise ValueError(f"test provider must disable {flag}")
        children = re.findall(r"(?m)^ *E: ([^\s(]+)[^\n]*\n((?: +A:[^\n]*\n?)*)", scope)
        if path is None:
            if children:
                raise ValueError("unexpected document provider child")
            return
        if len(children) != 1 or children[0][0] != "grant-uri-permission":
            raise ValueError("expected one clipboard provider path grant")
        values = children[0][1].splitlines()
        if len(values) != 1 or not re.search(
                rf'android:path(?:\([^)]*\))?="{re.escape(path)}"(?:\s|$)', values[0]):
            raise ValueError("clipboard provider grant must be exact-path only")

    check(providers[0], DOCUMENT_PROVIDER, DOCUMENT_AUTHORITY)
    if clipboard:
        check(providers[1], CLIPBOARD_PROVIDER, CLIPBOARD_AUTHORITY, CLIPBOARD_PATH)


def check_voip_instrumentation(tree, expected):
    matches = re.findall(r"(?m)^ *E: instrumentation[^\n]*\n((?: +A:[^\n]*\n)*)", tree)
    if not expected and not matches:
        return
    if not expected or len(matches) != 1:
        raise ValueError("unexpected instrumentation declaration")
    for key, value in (("name", VOIP_INSTRUMENTATION), ("targetPackage", PACKAGE)):
        pattern = rf'android:{key}[^=]*="{re.escape(value)}"(?:\s|$)'
        if not re.search(pattern, matches[0]):
            raise ValueError(f"incorrect test instrumentation {key}")


def add_voip_fixture(root, sdk, platform):
    source = Path(__file__).with_name("art") / "VoipEndpointsInstrumentation.java"
    compiled = root / "voip-fixture"
    compiled.mkdir()
    provider = source.with_name("DocumentSaveFixtureProvider.java")
    run("javac", "-source", "8", "-target", "8", "-bootclasspath", platform,
        "-d", compiled, source, provider, source.with_name("DocumentGrantClientFixture.java"),
        source.with_name("ClipboardUriFixtureProvider.java"),
        source.with_name("AudioFocusFixtureActivity.java"),
        source.with_name("GallerySharesheetFixture.java"), source.with_name("DocumentPickerFixture.java"),
        source.with_name("PhotoReselectionFixture.java"))
    classes = sorted(compiled.rglob("*.class"))
    run(sdk / "d8", "--min-api", "26", "--lib", platform, "--output", compiled, *classes)
    dex = compiled / "classes.dex"
    description = run(sdk / "dexdump", dex, capture=True)
    if (not 0x70 <= dex.stat().st_size <= LIMIT_DEX
            or f"L{VOIP_INSTRUMENTATION.replace('.', '/')};" not in description
            or "Landroid/app/Instrumentation;" not in description
            or f"L{DOCUMENT_PROVIDER.replace('.', '/')};" not in description
            or f"L{DOCUMENT_GRANT_CLIENT.replace('.', '/')};" not in description
            or f"L{AUDIO_FOCUS_CLIENT.replace('.', '/')};" not in description
            or "Landroid/content/ContentProvider;" not in description):
        raise ValueError("unexpected VoIP instrumentation DEX")
    shutil.copyfile(dex, root / "classes3.dex")
    return (
        f'<instrumentation android:name="{VOIP_INSTRUMENTATION}" '
        f'android:targetPackage="{PACKAGE}" />'
    )



def check_inert_overlay(path, package, service):
    android = "{http://schemas.android.com/apk/res/android}"
    root = ET.parse(path).getroot()
    expected = {
        android + "name": service,
        android + "exported": "true",
        android + "permission": "android.permission.BIND_TELECOM_CONNECTION_SERVICE",
    }
    def child_names(node):
        return [child.tag for child in node]
    if root.tag != "manifest" or root.attrib != {"package": package} or child_names(root) != ["application"]:
        raise ValueError("unexpected Telecom binding overlay scope")
    app = root.find("application")
    if app.attrib or child_names(app) != ["service"]:
        raise ValueError("Telecom binding overlay must contain only one service")
    node = app.find("service")
    if node.attrib != expected or child_names(node) != ["intent-filter"]:
        raise ValueError("Telecom binding overlay service must be protected")
    filter_node = node.find("intent-filter")
    if (filter_node.attrib or child_names(filter_node) != ["action"]
            or filter_node.find("action").attrib != {android + "name": "android.telecom.ConnectionService"}):
        raise ValueError("incorrect inert binding action")


def verify_binding_bundle(root, cli, sdk, platform):
    output = root / "binding-overlay"
    run(cli, "telecom-binding", "--package-id", PACKAGE, "--service-class", VOIP_INERT_SERVICE,
        "--output", output)
    dex = output / "telecom-binding.dex"
    overlay = output / "AndroidManifest.telecom.xml"
    if dex.read_bytes() != (root / "classes4.dex").read_bytes():
        raise ValueError("CLI binding class differs from the declarative DEX")
    check_inert_overlay(overlay, PACKAGE, VOIP_INERT_SERVICE)
    preview = root / "binding-manifest-preview.apk"
    # Only verify compilation. This separate APK is never installed, signed,
    # or merged into the permission-free emulator fixture.
    preview_manifest = output / "AndroidManifest.xml"
    shutil.copyfile(overlay, preview_manifest)
    run(sdk / "aapt", "package", "-f", "-M", preview_manifest, "-I", platform, "-F", preview)
    tree = run(sdk / "aapt", "dump", "xmltree", preview, "AndroidManifest.xml", capture=True)
    if ("android.permission.BIND_TELECOM_CONNECTION_SERVICE" not in tree
            or VOIP_INERT_SERVICE not in tree
            or "android.telecom.ConnectionService" not in tree
            or re.search(r"(?m)^ *E: uses-permission", tree)):
        raise ValueError("compiled Telecom overlay differs from the protected declaration")
    print("Verified protected Telecom binding overlay without installation")

def bundled_mp4():
    fixture = Path(__file__).with_name("bundled-aac.mp4.b64").read_bytes()
    payload = base64.b64decode(b"".join(fixture.splitlines()), validate=True)
    if not 12 <= len(payload) <= 4096 or payload[4:8] != b"ftyp":
        raise ValueError("invalid bundled silent AAC MP4 fixture")
    return payload


def bundled_png():
    fixture = Path(__file__).with_name("bundled-rgba.png.b64").read_bytes()
    payload = base64.b64decode(b"".join(fixture.splitlines()), validate=True)
    if not 16 <= len(payload) <= 512 or payload[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("invalid bundled synthetic RGBA PNG fixture")
    return payload


def check_bundled_pair(apk, fixture, stored, deflated):
    for name, encoding in ((stored, zipfile.ZIP_STORED),
                           (deflated, zipfile.ZIP_DEFLATED)):
        entries = [entry for entry in apk.infolist() if entry.filename == name]
        if (len(entries) != 1 or entries[0].header_offset <= 0
                or entries[0].compress_type != encoding or apk.read(entries[0]) != fixture):
            raise ValueError(f"incorrect APK extent for {name}")


def build(source, callback, cli, sdk, platform, abi, output,
          voip_art=False, notification_art=False, photo_art=False):
    if photo_art and not notification_art:
        raise ValueError("photo reselection needs the separate generated permission fixture APK")
    if notification_art and (not voip_art or abi != "x86_64"):
        raise ValueError("notification fixture requires the x86_64 disposable instrumentation APK")
    if output.exists():
        raise ValueError("refusing to overwrite an existing output APK")
    with callback.open("rb") as f:
        expected = f.read(LIMIT_DEX + 1)
    check_packaging(source, abi, LIBRARY, expected)
    check_manifest(run(sdk / "aapt", "dump", "badging", source, capture=True),
                   PACKAGE, 26, abi)
    run(sdk / "apksigner", "verify", source)
    native_path = f"lib/{abi}/{LIBRARY}"
    bundled = bundled_mp4()
    png = bundled_png()
    with tempfile.TemporaryDirectory(prefix="lutinrs-cloud-smoke-") as scratch:
        root = Path(scratch)
        spec_root = Path(__file__).resolve().parents[1] / "lutinrs/specs"
        classes = [
            ("classes.dex", "cloud-activity.toml", CLASS, "Landroid/app/NativeActivity;"),
            ("classes2.dex", "cloud-receiver.toml", RECEIVER, "Landroid/content/BroadcastReceiver;"),
        ]
        if voip_art:
            classes.append(("classes4.dex", "cloud-telecom-binding.toml", VOIP_INERT_SERVICE,
                            "Landroid/telecom/ConnectionService;"))
        if notification_art:
            classes.append(("classes5.dex", "cloud-permission-activity.toml", PERMISSION_CLIENT,
                            "Landroid/app/Activity;"))
        for filename, spec, class_name, superclass in classes:
            dex = root / filename
            run(cli, "emit", spec_root / spec, "-o", dex)
            if not 0x70 <= dex.stat().st_size <= LIMIT_DEX:
                raise ValueError(f"{filename} has an invalid size")
            description = run(sdk / "dexdump", dex, capture=True)
            if f"L{class_name.replace('.', '/')};" not in description or superclass not in description:
                raise ValueError(f"{filename} does not describe the expected component")
            if class_name == VOIP_INERT_SERVICE and ("<clinit>" in description or "loadLibrary" in description):
                raise ValueError("inert Telecom fixture contains a class initializer")
        manifest = root / "AndroidManifest.xml"
        components = [filename for filename, *_ in classes]
        instruments = add_voip_fixture(root, sdk, platform) if voip_art else ""
        if voip_art:
            verify_binding_bundle(root, cli, sdk, platform)
            components.append("classes3.dex")
        components.sort()
        provider = (
            f'<provider android:name="{DOCUMENT_PROVIDER}" android:authorities="{DOCUMENT_AUTHORITY}" '
            'android:exported="false" android:grantUriPermissions="false" />'
            f'<provider android:name="{CLIPBOARD_PROVIDER}" android:authorities="{CLIPBOARD_AUTHORITY}" '
            'android:exported="false" android:grantUriPermissions="false">'
            f'<grant-uri-permission android:path="{CLIPBOARD_PATH}" /></provider>'
            if voip_art else ""
        )
        client = (
            f'<activity android:name="{DOCUMENT_GRANT_CLIENT}" android:exported="false" />'
            f'<activity android:name="{AUDIO_FOCUS_CLIENT}" android:exported="false" '
            f'android:enableOnBackInvokedCallback="true" />'
            if voip_art else ""
        )
        if notification_art:
            client += (f'<activity android:name="{PERMISSION_CLIENT}" android:exported="false" '
                       'android:launchMode="singleTop" />')
        permissions = [POST_NOTIFICATIONS_PERMISSION] if notification_art else []
        if photo_art:
            permissions.extend(PHOTO_PERMISSIONS)
        uses_permissions = "".join(f'<uses-permission android:name="{name}" />' for name in permissions)
        manifest.write_text(MANIFEST.replace("<!--instrumentation-fixtures-->", instruments)
                            .replace("<!--private-provider-fixture-->", provider)
                            .replace("<!--private-document-grant-client-->", client)
                            .replace("<!--notification-fixture-permission-->",
                                uses_permissions)
                            .replace("<!--grant-fixture-queries-->",
                                '<queries><package android:name="dev.lutinrs.document.fixture" />'
                                '<package android:name="dev.lutinrs.document.picker" /></queries>'
                                if voip_art else ""), encoding="utf-8")
        unsigned = root / "unsigned.apk"
        run(sdk / "aapt", "package", "-f", "-M", manifest, "-I", platform,
            "-F", unsigned)
        with zipfile.ZipFile(source) as original, zipfile.ZipFile(unsigned, "a") as result:
            # Repackage only the fixed demo library, never copy arbitrary ZIP paths.
            native = [entry for entry in original.infolist()
                      if entry.filename.startswith("lib/") and not entry.is_dir()]
            if len(native) != 1 or native[0].filename != native_path:
                raise ValueError("expected one native library for the selected ABI")
            result.writestr(native_path, original.read(native[0]),
                            compress_type=zipfile.ZIP_STORED)
            assets = [entry for entry in original.infolist()
                      if entry.filename.startswith("assets/") and not entry.is_dir()]
            fixture = (Path(__file__).resolve().parents[2] / "examples/runnable" / ASSET).read_bytes()
            if len(assets) != 1 or assets[0].filename != ASSET or assets[0].file_size != len(fixture):
                raise ValueError("source APK must have the single demo asset fixture")
            if original.read(assets[0]) != fixture:
                raise ValueError("source APK asset differs from the build fixture")
            result.writestr(ASSET, fixture, compress_type=zipfile.ZIP_DEFLATED)
            result.writestr(STORED_ASSET, fixture, compress_type=zipfile.ZIP_STORED)
            result.writestr(STORED_MP4, bundled, compress_type=zipfile.ZIP_STORED)
            result.writestr(DEFLATED_MP4, bundled, compress_type=zipfile.ZIP_DEFLATED)
            result.writestr(STORED_PNG, png, compress_type=zipfile.ZIP_STORED)
            result.writestr(DEFLATED_PNG, png, compress_type=zipfile.ZIP_DEFLATED)
            for filename in components:
                result.write(root / filename, filename, compress_type=zipfile.ZIP_STORED)
        aligned = root / "aligned.apk"
        run(sdk / "zipalign", "-P", "16", "-f", "4", unsigned, aligned)
        # Disposable debug key only. Never use a user's release key or existing keystore.
        key = root / "smoke.jks"
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "androiddebugkey", "-dname",
            "CN=LutinRS Disposable Smoke", "-keyalg", "RSA", "-keysize", "2048",
            "-validity", "365", "-storetype", "JKS")
        signed = root / "signed.apk"
        run(sdk / "apksigner", "sign", "--ks", key, "--ks-key-alias", "androiddebugkey",
            "--ks-pass", "pass:android", "--key-pass", "pass:android",
            "--out", signed, aligned)
        run(sdk / "apksigner", "verify", signed)
        run(sdk / "zipalign", "-c", "-P", "16", "4", signed)
        badging = run(sdk / "aapt", "dump", "badging", signed, capture=True)
        check_manifest(badging, PACKAGE, 26, abi)
        if f"launchable-activity: name='{CLASS}'" not in badging:
            raise ValueError("signed APK lacks the generated launcher")
        tree = run(sdk / "aapt", "dump", "xmltree", signed, "AndroidManifest.xml", capture=True)
        check_receiver_manifest(tree, badging, notification_art=notification_art, photo_art=photo_art)
        activities = re.findall(r"(?m)^ *E: activity[^\n]*\n((?: +A:[^\n]*\n)*)", tree)
        for client_name, enabled in ((DOCUMENT_GRANT_CLIENT, voip_art),
                                     (AUDIO_FOCUS_CLIENT, voip_art),
                                     (PERMISSION_CLIENT, notification_art)):
            matches = [x for x in activities if client_name in x]
            if len(matches) != int(enabled) or any(
                not re.search(r"android:exported[^=]*=\(type 0x12\)0x0(?:\s|$)", x) for x in matches
            ):
                raise ValueError(f"unexpected disposable client Activity: {client_name}")
        check_document_provider(tree, voip_art, clipboard=voip_art)
        check_voip_instrumentation(tree, voip_art)
        if re.search(r"(?m)^ *E: service(?:\s|$)", tree):
            raise ValueError("disposable inert Telecom fixture must never declare a service")
        check_packaging(signed, abi, LIBRARY, expected)
        with zipfile.ZipFile(signed) as final:
            check_bundled_pair(final, bundled, STORED_MP4, DEFLATED_MP4)
            check_bundled_pair(final, png, STORED_PNG, DEFLATED_PNG)
            assets = [i for i in final.infolist() if i.filename == ASSET]
            stored = [i for i in final.infolist() if i.filename == STORED_ASSET]
            if (len(assets) != 1 or assets[0].compress_type != zipfile.ZIP_DEFLATED
                    or final.read(assets[0]) != fixture or len(stored) != 1
                    or stored[0].compress_type != zipfile.ZIP_STORED or final.read(stored[0]) != fixture):
                raise ValueError("signed APK asset fixtures differ from expected storage and bytes")
            for filename in components:
                entries = [i for i in final.infolist() if i.filename == filename]
                if len(entries) != 1 or final.read(entries[0]) != (root / filename).read_bytes():
                    raise ValueError(f"signed APK {filename} differs from generated component")
        if signed.stat().st_size > LIMIT_APK:
            raise ValueError("signed APK exceeds smoke size limit")
        # The final path is created only after all verification. No overwrite.
        with output.open("xb") as dest, signed.open("rb") as src:
            try:
                shutil.copyfileobj(src, dest)
            except OSError:
                dest.close()
                output.unlink(missing_ok=True)
                raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-apk", type=Path, required=True)
    parser.add_argument("--callback-dex", type=Path, required=True)
    parser.add_argument("--lutinrs", type=Path, required=True, help="built host CLI")
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--android-jar", type=Path, required=True)
    parser.add_argument("--abi", choices=("arm64-v8a", "x86_64"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--voip-art", action="store_true", help="embed disposable API 34+ instrumentation")
    parser.add_argument("--notification-art", action="store_true", help="allow API 35 synthetic notification ledger instrumentation")
    parser.add_argument("--photo-art", action="store_true", help="allow only the isolated image/partial-media fixture")
    args = parser.parse_args()
    try:
        build(args.source_apk.resolve(), args.callback_dex.resolve(),
              args.lutinrs.resolve(), args.build_tools.resolve(),
              args.android_jar.resolve(), args.abi, args.output.absolute(), args.voip_art,
              args.notification_art, args.photo_art)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        print(f"Cloud smoke packaging failed: {error}", file=sys.stderr)
        return 1
    print(f"Verified disposable cloud-test APK: {args.output}")
    print("Packaging only. No device was started and no cloud quota was used.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
