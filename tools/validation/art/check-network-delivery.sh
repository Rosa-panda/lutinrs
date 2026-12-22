#!/usr/bin/env bash
# Installs only the isolated disposable observer on the CI emulator.
set -euo pipefail
apk=${1:?Pass the isolated network probe APK}
readonly component=dev.lutinrs.networkprobe/dev.lutinrs.runnable.NetworkDeliveryProbe
readonly marker='INSTRUMENTATION_RESULT: lutinrs_network_delivery=received Android default-network capabilities and unregistered on ART'
timeout 30 adb -s emulator-5554 install -r "$apk"
result=$(timeout 35 adb -s emulator-5554 shell am instrument -w -r "$component" | tr -d '\r')
printf '%s\n' "$result"
test "$(grep -Fxc "$marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_network_policy=received Android app default-network policy on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
