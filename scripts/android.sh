#!/usr/bin/env bash
# Builds Surco for Android and, unless --no-run, installs and opens it on the running
# emulator or connected phone.  Usage: scripts/android.sh [--release] [--arm] [--no-run]
# The emulator is x86_64, so that is the default ABI; --arm builds for phones.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
abi=x86_64 profile=() variant=debug run=true
for arg in "$@"; do
    case $arg in
        --release) profile=(--release) variant=release ;;
        --arm) abi=arm64-v8a ;;
        --no-run) run=false ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done
cd "$root/crates/mobile"
cargo ndk -t "$abi" --platform 31 --link-libcxx-shared -o "$root/android/app/src/main/jniLibs" build "${profile[@]}"
cd "$root/android"
echo "sdk.dir=$ANDROID_HOME" > local.properties
./gradlew -q "assemble${variant^}"
apk=app/build/outputs/apk/$variant/app-$variant.apk
echo "APK: $root/android/$apk"
if $run; then
    adb=$ANDROID_HOME/platform-tools/adb
    "$adb" install -r "$apk"
    "$adb" shell am start -n io.github.niiihuel.surco/dev.gpui.mobile.GpuiActivity
fi
