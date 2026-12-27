#!/bin/sh
# Build the Rust library and host, then run on the selected ARM64 device.
set -eu
cd "$(dirname "$0")/android/platform/android"
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-"$HOME/Library/Android/sdk"}}
export ANDROID_HOME="$sdk"
adb="$sdk/platform-tools/adb"
if [ ! -x "$adb" ]; then
    echo "Set ANDROID_HOME to the Android SDK containing platform-tools." >&2
    exit 1
fi

# adb honours ANDROID_SERIAL and refuses to guess between multiple devices.
"$adb" get-state >/dev/null
./gradlew :app:assembleDebug
"$adb" install -r app/build/outputs/apk/debug/app-debug.apk
exec "$adb" shell am start -W -n dev.notum.android/.MainActivity
