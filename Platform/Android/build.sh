#!/usr/bin/env bash
# Builds the app for phones, or for the emulator with --emulator, and prints where it is.
#   --demo     with an engine that makes everything up: no network, account or sound
#   --install  puts it on what `adb devices` shows, and opens it
# JOBS says how many files are compiled at once, and MORPHGLASS where its checkout is.
set -euo pipefail
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
morphglass=${MORPHGLASS:-$root/../UIKit-components}
abi=arm64-v8a demo=OFF install=false
for arg in "$@"; do
    case $arg in
        --emulator) abi=x86_64 ;;
        --demo) demo=ON ;;
        --install) install=true ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done
build=$root/.build/android-$abi
cmake -G Ninja -S "$root" -B "$build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI="$abi" -DANDROID_PLATFORM=android-26 -DANDROID_STL=c++_static \
    -DMUSIC_MORPHGLASS="$morphglass" -DMUSIC_DEMO="$demo"
cmake --build "$build" --target MusicAndroid --parallel "${JOBS:-8}"
rm -rf app/src/main/jniLibs
mkdir -p "app/src/main/jniLibs/$abi"
"$ndk"/toolchains/llvm/prebuilt/*/bin/llvm-strip "$build/libMusicAndroid.so" -o "app/src/main/jniLibs/$abi/libMusicAndroid.so"
./gradlew -q assembleDebug -Pmorphglass="$(cd "$morphglass" && pwd)"
apk=$PWD/app/build/outputs/apk/debug/app-debug.apk
echo "$apk"
if $install; then
    "$ANDROID_HOME/platform-tools/adb" install -r "$apk"
    "$ANDROID_HOME/platform-tools/adb" shell am start -n io.github.niiihuel.surco/io.github.niiihuel.music.MusicActivity
fi
