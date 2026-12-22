"""Pure tests of the manifest acceptance check (no SDK or device needed)."""
import unittest

from build_cloud_smoke_apk import check_receiver_manifest

VALID = '''      E: receiver (line=13)
        A: android:name(0x01010003)="dev.lutinrs.runnable.CloudReceiver" (Raw: "dev.lutinrs.runnable.CloudReceiver")
        A: android:exported(0x01010010)=(type 0x12)0x0
'''


class ReceiverManifestTests(unittest.TestCase):
    def test_accepts_one_explicit_non_exported_receiver(self):
        check_receiver_manifest(VALID, "")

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
