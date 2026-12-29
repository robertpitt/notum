#!/usr/bin/env bash
# Compare the working tree with a Git revision. Requires an explicit target
# and the same installed SDK, NDK, Rust target and JDK as the release build.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${ANDROID_SERIAL:?Set ANDROID_SERIAL to the dedicated test device or emulator}"
base=$(git rev-parse --verify "${1:-f9615ca}^{commit}")
mkdir -p build
work=$(mktemp -d "$PWD/build/android-bridge.XXXXXXXX")
echo "Writing APKs, inputs and results under $work"
echo "$base" > "$work/revision"
mkdir -p "$work/before"
git archive "$base" | tar -xf - -C "$work/before"
cmp examples/kitchen-sync.notum "$work/before/examples/kitchen-sync.notum"
# Both scratch APKs must remain installable over each other across version bumps.
version_code=$(awk '$1 == "versionCode" {print $2}' apps/android/platform/android/app/build.gradle)
[[ $version_code =~ ^[0-9]+$ ]]

build_bridge_apks() {
    local name=$1 root=$2
    local project="$work/$name/apps/android/platform/android"
    local bench=app/src/androidTest/java/dev/notum/android/BridgeBenchmark.java
    local libs="$project/app/build/generated/jniLibs/release/arm64-v8a"
    (
        cd "$root/apps/android"
        cargo ndk -t arm64-v8a -P 26 build --lib --locked --release
    )
    if [[ "$name" == after ]]; then
        mkdir -p "$project/app" "$work/after/crates/gpui-android"
        cp -R apps/android/platform/android/{gradle,gradle.properties,gradlew,settings.gradle} "$project/"
        cp -R apps/android/platform/android/app/{build.gradle,src} "$project/app/"
        cp -R crates/gpui-android/java "$work/after/crates/gpui-android/"
    fi
    cp "apps/android/platform/android/$bench" "$project/$bench"
    cp "apps/android/platform/android/${bench%/*}/ReaderTest.java" "$project/${bench%/*}/ReaderTest.java"
    mkdir -p "$libs"
    cp "$root/apps/android/target/aarch64-linux-android/release/libnotum_android.so" "$libs/"
    # Only the scratch projects get a debug signature and separate package ID.
    cat >> "$project/app/build.gradle" <<'GRADLE'

android {
    defaultConfig.applicationId 'dev.notum.android.bridgebench'
    defaultConfig.versionCode project.property("benchmarkVersionCode").toInteger()
    buildTypes.release.signingConfig signingConfigs.debug
    testBuildType 'release'
}
GRADLE
    (cd "$project" && ./gradlew -PbenchmarkVersionCode="$version_code" -x :app:buildRustRelease :app:assembleRelease :app:assembleReleaseAndroidTest)
}

build_bridge_apks before "$work/before"
build_bridge_apks after "$PWD"

for run in 1 2 3; do
    for reverse in false true; do
        sides="before after"
        if [[ "$reverse" == true ]]; then sides="after before"; fi
        for side in $sides; do
            apk="$work/$side/apps/android/platform/android/app/build/outputs/apk"
            adb install -r "$apk/release/app-release.apk"
            adb install -r "$apk/androidTest/release/app-release-androidTest.apk"
            # Discard only this benchmark's session before loading the fixture.
            adb shell pm clear dev.notum.android.bridgebench
            out="$work/$side-$reverse-$run.log"
            adb shell am instrument -w -e bridgeBenchmark true -e reverse "$reverse" \
                -e class dev.notum.android.BridgeBenchmark \
                dev.notum.android.bridgebench.test/androidx.test.runner.AndroidJUnitRunner | tee "$out"
            grep -q "OK (1 test)" "$out"
        done
    done
done
python3 apps/android/summarize-bridge.py "$work" | tee "$work/summary.csv"
