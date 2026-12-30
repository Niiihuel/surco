#!/usr/bin/env bash
# Builds the app for phones, or for the emulator with --emulator, and prints where it is.
#   --32       for the televisions that only run 32 bits
#   --demo     with an engine that makes everything up: no network, account or sound
#   --release  as people get it, which cannot be debugged
#   --install  puts it on what `adb devices` shows, and opens it
# JOBS says how many files are compiled at once. Morphglass comes from GitHub, or from the checkout that MORPHGLASS says.
set -euo pipefail
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
morphglass=${MORPHGLASS:-}
abi=arm64-v8a demo=OFF install=false kind=debug task=assembleDebug
for arg in "$@"; do
    case $arg in
        --emulator) abi=x86_64 ;;
        --32) abi=armeabi-v7a ;;
        --demo) demo=ON ;;
        --release) kind=release task=assembleRelease ;;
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
# Where CMake put GitHub's.
morphglass=${morphglass:-$build/_deps/morphglass-src}
rm -rf app/src/main/jniLibs
mkdir -p "app/src/main/jniLibs/$abi"
"$ndk"/toolchains/llvm/prebuilt/*/bin/llvm-strip "$build/libMusicAndroid.so" -o "app/src/main/jniLibs/$abi/libMusicAndroid.so"
./gradlew -q "$task" -Pmorphglass="$(cd "$morphglass" && pwd)"
apk=$PWD/app/build/outputs/apk/$kind/app-$kind.apk
echo "$apk"
if $install; then
    "$ANDROID_HOME/platform-tools/adb" install -r "$apk"
    "$ANDROID_HOME/platform-tools/adb" shell am start -n io.github.niiihuel.surco/io.github.niiihuel.music.MusicActivity
fi
