#!/usr/bin/env bash
set -euo pipefail
helper_apk=${1:?fixture APK}
package=dev.lutinrs.runnable
helper=dev.lutinrs.document.fixture
component="$package/$package.VoipEndpointsInstrumentation"
adb_ci() { timeout 25 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
adb_ci install -r "$helper_apk"
trap 'adb_ci uninstall "$helper" >/dev/null || true' EXIT
adb_ci shell am force-stop "$package"
out=$(mktemp)
trap 'rm -f "$out"; adb_ci uninstall "$helper" >/dev/null || true' EXIT
if ! timeout 95 adb -s emulator-5554 shell am instrument -w -r \
  -e gallerySharesheetFixture true "$component" >"$out"; then
  cat "$out"
  exit 1
fi
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_sharesheet_real=verified cancel preserves one saved GIF and a second UID reads exact bytes after chooser selection' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
