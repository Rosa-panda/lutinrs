"""Pure tests of the manifest acceptance check (no SDK or device needed)."""
import io
from pathlib import Path
import tempfile
import unittest
import zipfile

from build_cloud_smoke_apk import (
    DEFLATED_MP4, STORED_MP4, bundled_mp4, check_bundled_pair, check_receiver_manifest,
    DEFLATED_PNG, STORED_PNG, bundled_png, check_voip_instrumentation, check_document_provider, check_inert_overlay,
)

VALID = '''      E: receiver (line=13)
        A: android:name(0x01010003)="dev.lutinrs.runnable.CloudReceiver" (Raw: "dev.lutinrs.runnable.CloudReceiver")
        A: android:exported(0x01010010)=(type 0x12)0x0
'''


class ReceiverManifestTests(unittest.TestCase):
    def test_accepts_one_explicit_non_exported_receiver(self):
        check_receiver_manifest(VALID, "")

    def test_notification_permission_only_in_explicit_opt_in(self):
        notification = "uses-permission: name='android.permission.POST_NOTIFICATIONS'\n"
        check_receiver_manifest(VALID, notification, notification_art=True)
        for badging, opted_in in [
            (notification, False),
            ("", True),
            (notification + notification, True),
            (notification + "uses-permission: name='android.permission.INTERNET'\n", True),
            ("uses-permission-sdk-23: name='android.permission.POST_NOTIFICATIONS'\n", True),
        ]:
            with self.assertRaises(ValueError):
                check_receiver_manifest(VALID, badging, notification_art=opted_in)

    def test_photo_permissions_are_limited_to_the_opt_in_profile(self):
        def entry(name):
            return f"uses-permission: name='android.permission.{name}'\n"

        notification = entry("POST_NOTIFICATIONS")
        images = entry("READ_MEDIA_IMAGES")
        partial = entry("READ_MEDIA_VISUAL_USER_SELECTED")
        check_receiver_manifest(VALID, partial + images + notification,
                                notification_art=True, photo_art=True)
        for badging, enabled in (
            (notification + images + partial, False),
            (notification + images, True),
            (notification + images + partial + partial, True),
            (notification + images + partial + entry("READ_MEDIA_VIDEO"), True),
        ):
            with self.subTest(badging=badging, enabled=enabled), self.assertRaises(ValueError):
                check_receiver_manifest(VALID, badging, notification_art=True, photo_art=enabled)

    def test_rejects_other_or_exported_receiver(self):
        for value in (
            VALID + VALID,
            VALID.replace("0x12)0x0", "0x12)0xffffffff"),
            VALID.replace("CloudReceiver", "CloudReceiverElse"),
            VALID.replace('A: android:exported', 'A: another:exported'),
            "",
        ):
            with self.subTest(value=value), self.assertRaises(ValueError):
                check_receiver_manifest(value, "")

    def test_rejects_any_permission(self):
        with self.assertRaises(ValueError):
            check_receiver_manifest(VALID, "uses-permission: name='android.permission.INTERNET'\n")

class DocumentProviderManifestTests(unittest.TestCase):
    def test_private_provider_only_for_explicit_art_fixture(self):
        provider = (
            '    E: provider (line=1)\n'
            '      A: android:name(0x01010003)="dev.lutinrs.runnable.DocumentSaveFixtureProvider"\n'
            '      A: android:authorities(0x01010018)="dev.lutinrs.runnable.fixture.save"\n'
            '      A: android:exported(0x01010010)=(type 0x12)0x0\n'
            '      A: android:grantUriPermissions(0x0101001b)=(type 0x12)0x0\n'
        )
        check_document_provider(provider, True)
        check_document_provider("", False)
        for entry, expected in [
            (provider, False), ("", True),
            (provider.replace("0x12)0x0", "0x12)0xffffffff"), True),
            (provider.replace("dev.lutinrs.runnable.fixture.save", "dev.other"), True),
        ]:
            with self.assertRaises(ValueError):
                check_document_provider(entry, expected)


    def test_clipboard_provider_grants_one_path_and_is_not_exported(self):
        document = (
            '    E: provider (line=1)\n'
            '      A: android:name(0x01010003)="dev.lutinrs.runnable.DocumentSaveFixtureProvider"\n'
            '      A: android:authorities(0x01010018)="dev.lutinrs.runnable.fixture.save"\n'
            '      A: android:exported(0x01010010)=(type 0x12)0x0\n'
            '      A: android:grantUriPermissions(0x0101001b)=(type 0x12)0x0\n'
        )
        clipboard = (
            '    E: provider (line=2)\n'
            '      A: android:name(0x01010003)="dev.lutinrs.runnable.ClipboardUriFixtureProvider"\n'
            '      A: android:authorities(0x01010018)="dev.lutinrs.runnable.fixture.clipboard"\n'
            '      A: android:exported(0x01010010)=(type 0x12)0x0\n'
            '      A: android:grantUriPermissions(0x0101001b)=(type 0x12)0x0\n'
            '      E: grant-uri-permission (line=3)\n'
            '        A: android:path(0x0101002a)="/one-synthetic-uri"\n'
        )
        check_document_provider(document + clipboard, True, clipboard=True)
        for invalid in [
            clipboard.replace("android:path(", "android:pathPrefix("),
            clipboard.replace("/one-synthetic-uri", "/"),
            clipboard.replace("0x12)0x0", "0x12)0xffffffff"),
            clipboard + '      E: grant-uri-permission (line=4)\n',
        ]:
            with self.assertRaises(ValueError):
                check_document_provider(document + invalid, True, clipboard=True)


class VoipInstrumentationManifestTests(unittest.TestCase):
    def test_optional_same_package_only(self):
        entry = (
            '    E: instrumentation (line=19)\n'
            '      A: android:name(0x01010003)="dev.lutinrs.runnable.VoipEndpointsInstrumentation"\n'
            '      A: android:targetPackage(0x01010021)="dev.lutinrs.runnable"\n'
        )
        check_voip_instrumentation("", False)
        check_voip_instrumentation(entry, True)
        for invalid, expected in ((entry, False), ("", True), (entry + entry, True),
                                  (entry.replace('runnable"','other"'), True)):
            with self.subTest(invalid=invalid, expected=expected), self.assertRaises(ValueError):
                check_voip_instrumentation(invalid, expected)


class InertOverlayTests(unittest.TestCase):
    def test_only_protected_binding_service_is_allowed(self):
        overlay = """
        <manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.test">
          <application>
            <service android:name="dev.test.Binding" android:exported="true"
                     android:permission="android.permission.BIND_TELECOM_CONNECTION_SERVICE">
              <intent-filter><action android:name="android.telecom.ConnectionService" /></intent-filter>
            </service>
          </application>
        </manifest>
        """
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "manifest.xml"
            path.write_text(overlay)
            check_inert_overlay(path, "dev.test", "dev.test.Binding")
            for invalid in (
                overlay.replace("dev.test.Binding", "dev.foreign.Binding"),
                overlay.replace('android:exported="true"', 'android:exported="false"'),
                overlay.replace("BIND_TELECOM_CONNECTION_SERVICE", "INTERNET"),
                overlay.replace("<application>", '<uses-permission android:name="android.permission.MANAGE_OWN_CALLS"/><application>'),
            ):
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    path.write_text(invalid)
                    check_inert_overlay(path, "dev.test", "dev.test.Binding")


class BundledAssetTests(unittest.TestCase):
    def test_required_storage_and_nonzero_archive_offsets(self):
        for stored_encoding, prefixed, accepted in (
            (zipfile.ZIP_STORED, True, True),
            (zipfile.ZIP_DEFLATED, True, False),
            (zipfile.ZIP_STORED, False, False),
        ):
            with self.subTest(stored_encoding=stored_encoding, prefixed=prefixed):
                fixture = bundled_mp4()
                with zipfile.ZipFile(io.BytesIO(), "w") as apk:
                    if prefixed:
                        apk.writestr("prefix", b"fixture archive prefix")
                    apk.writestr(STORED_MP4, fixture, compress_type=stored_encoding)
                    apk.writestr(DEFLATED_MP4, fixture, compress_type=zipfile.ZIP_DEFLATED)
                    if accepted:
                        check_bundled_pair(apk, fixture, STORED_MP4, DEFLATED_MP4)
                    else:
                        with self.assertRaises(ValueError):
                            check_bundled_pair(apk, fixture, STORED_MP4, DEFLATED_MP4)

    def test_bundled_png_pair_has_exact_bytes_and_encodings(self):
        png = bundled_png()
        with zipfile.ZipFile(io.BytesIO(), "w") as apk:
            apk.writestr("prefix", b"fixture archive prefix")
            apk.writestr(STORED_PNG, png, compress_type=zipfile.ZIP_STORED)
            apk.writestr(DEFLATED_PNG, png, compress_type=zipfile.ZIP_DEFLATED)
            check_bundled_pair(apk, png, STORED_PNG, DEFLATED_PNG)
            with self.assertRaises(ValueError):
                check_bundled_pair(apk, png + b"x", STORED_PNG, DEFLATED_PNG)
