"""Host-only tests for the isolated conventionally permissioned probe."""
from pathlib import Path
import tempfile
import unittest
import xml.etree.ElementTree as ET

from build_binding_probe_apk import (
    ANDROID, BIND_JOB, BIND_TELECOM, JOB_SERVICE, NULL_SERVICE, OWN_CALLS, PACKAGE, PRIVATE_SERVICE, PROBE, RUST_SERVICE, SERVICE,
    manifest_from_overlay, verify_manifest,
)


class BindingProbeManifestTests(unittest.TestCase):
    def test_manifest_extends_only_the_protected_overlay(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            overlay = root / "overlay.xml"
            target = root / "AndroidManifest.xml"
            overlay.write_text(f'''<manifest xmlns:android="{ANDROID}" package="{PACKAGE}">
<application><service android:name="{SERVICE}" android:exported="true"
 android:permission="{BIND_TELECOM}">
<intent-filter><action android:name="android.telecom.ConnectionService"/></intent-filter>
</service></application></manifest>''')
            manifest_from_overlay(overlay, target)
            xml = ET.parse(target).getroot()
            self.assertEqual([c.tag for c in xml], ["uses-sdk", "uses-permission", "application", "instrumentation"])
            self.assertEqual(xml.find("uses-permission").attrib, {f"{{{ANDROID}}}name": OWN_CALLS})
            services = xml.findall(".//service")
            self.assertEqual(len(services), 5)
            expected = {f"{{{ANDROID}}}name": PRIVATE_SERVICE, f"{{{ANDROID}}}exported": "false"}
            self.assertEqual(services[0].get(f"{{{ANDROID}}}permission"), BIND_TELECOM)
            self.assertEqual(services[1].attrib, expected)
            self.assertEqual(services[2].attrib, {**expected, f"{{{ANDROID}}}name": NULL_SERVICE})
            self.assertEqual(services[3].attrib, {**expected, f"{{{ANDROID}}}name": RUST_SERVICE})
            self.assertEqual(services[4].attrib, {**expected, f"{{{ANDROID}}}name": JOB_SERVICE,
                                                 f"{{{ANDROID}}}permission": BIND_JOB})

    def test_signed_tree_rejects_weakened_or_additional_components(self):
        private = f'''    E: service (line=12)
      A: android:name(0x01010003)="{PRIVATE_SERVICE}"
      A: android:exported(0x01010010)=(type 0x12)0x0
'''
        null_service = private.replace(PRIVATE_SERVICE, NULL_SERVICE)
        rust_service = private.replace(PRIVATE_SERVICE, RUST_SERVICE)
        job = private.replace(PRIVATE_SERVICE, JOB_SERVICE) + f'      A: android:permission(0x01010006)="{BIND_JOB}"\n'
        tree = f'''    E: service (line=8)
      A: android:name(0x01010003)="{SERVICE}"
      A: android:permission(0x01010006)="{BIND_TELECOM}"
      A: android:exported(0x01010010)=(type 0x12)0xffffffff
      E: intent-filter (line=9)
        E: action (line=10)
          A: android:name(0x01010003)="android.telecom.ConnectionService"
{private}{null_service}{rust_service}{job}    E: instrumentation (line=14)
      A: android:name(0x01010003)="{PROBE}"
      A: android:targetPackage(0x01010021)="{PACKAGE}"
'''
        badging = f"package: name='{PACKAGE}'\nsdkVersion:'34'\nuses-permission: name='{OWN_CALLS}'\nnative-code: 'x86_64'\n"
        verify_manifest(tree, badging, "x86_64")
        for invalid in (
            tree.replace("0xffffffff", "0x0"),
            tree.replace(BIND_TELECOM, "android.permission.INTERNET"),
            tree.replace(PACKAGE, "dev.foreign"),
            tree.replace(private, ""),
            tree.replace(null_service, private),
            tree.replace(null_service, ""),
            tree.replace(rust_service, ""),
            tree.replace(job, ""),
            tree.replace(BIND_JOB, "android.permission.INTERNET"),
            tree.replace(job, job.replace("0x0\n", "0xffffffff\n")),
            tree.replace(private, private.replace("0x0\n", "0xffffffff\n")),
            tree.replace(private, private + private),
            tree.replace(private, private + '      A: android:permission(0x01010006)="android.permission.INTERNET"\n'),
            tree + "    E: receiver (line=20)\n",
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                verify_manifest(invalid, badging, "x86_64")
        with self.assertRaises(ValueError):
            verify_manifest(tree, badging + "uses-permission: name='android.permission.INTERNET'\n", "x86_64")


class ProbeClassPackagingTests(unittest.TestCase):
    def test_includes_anonymous_and_named_probe_classes_only(self):
        from build_binding_probe_apk import probe_class_files
        with tempfile.TemporaryDirectory() as root:
            parent = Path(root)
            source = parent / "TelecomBindingProbe.class"
            names = [
                source.name,
                "TelecomBindingProbe$1.class",
                "TelecomBindingProbe$GeneratedStepOnMain.class",
                "InertPrivateService.class",
                "AnotherProbe$1.class",
                "TelecomBindingProbe$NotBytecode.java",
            ]
            for name in names:
                (parent / name).touch()
            self.assertEqual([file.name for file in probe_class_files(source)], names[:3])
