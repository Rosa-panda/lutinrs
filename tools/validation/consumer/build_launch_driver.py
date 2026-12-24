#!/usr/bin/env python3
"""Build a standalone, permission-free instrumentation driver (no consumer input)."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

PACKAGE = "dev.lutinrs.consumerdriver"
CLASS = PACKAGE + ".ConsumerLaunchDriver"
MANIFEST = f"""<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="{PACKAGE}">
  <uses-sdk android:minSdkVersion="35" android:targetSdkVersion="35"/>
  <application android:usesCleartextTraffic="false"/>
  <instrumentation android:name="{CLASS}" android:targetPackage="{PACKAGE}"/>
</manifest>
"""


def run(*args):
    return subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE).stdout


def build(sdk, platform, out):
    with tempfile.TemporaryDirectory(prefix="lutinrs-launch-driver-") as work:
        root = Path(work)
        manifest = root / "AndroidManifest.xml"
        manifest.write_text(MANIFEST, encoding="utf-8")
        run("javac", "-source", "8", "-target", "8", "-bootclasspath", platform,
            "-d", root, Path(__file__).with_name("ConsumerLaunchDriver.java"))
        clazz = root / Path(*CLASS.split(".")).with_suffix(".class")
        run(sdk / "d8", "--min-api", "35", "--lib", platform, "--output", root, clazz)
        unsigned, aligned, signed = (root / (name + ".apk") for name in ("unsigned", "aligned", "signed"))
        run(sdk / "aapt", "package", "-f", "-M", manifest, "-I", platform, "-F", unsigned)
        with zipfile.ZipFile(unsigned, "a") as archive:
            archive.write(root / "classes.dex", "classes.dex", compress_type=zipfile.ZIP_STORED)
        run(sdk / "zipalign", "-f", "4", unsigned, aligned)
        key = root / "driver.jks"
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "androiddebugkey", "-dname", "CN=LutinRS Consumer Driver",
            "-keyalg", "RSA", "-keysize", "2048", "-validity", "365", "-storetype", "JKS")
        run(sdk / "apksigner", "sign", "--ks", key, "--ks-key-alias", "androiddebugkey",
            "--ks-pass", "pass:android", "--key-pass", "pass:android", "--out", signed, aligned)
        run(sdk / "apksigner", "verify", signed)
        badging = run(sdk / "aapt", "dump", "badging", signed)
        if (f"package: name='{PACKAGE}'" not in badging or "sdkVersion:'35'" not in badging
                or "uses-permission" in badging or "native-code" in badging
                or "launchable-activity" in badging):
            raise ValueError("driver must not add permissions, a launcher, or native libraries")
        with signed.open("rb") as src, out.open("xb") as dest:
            shutil.copyfileobj(src, dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("build-tools", "android-jar", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    build(args.build_tools, args.android_jar, args.output)
