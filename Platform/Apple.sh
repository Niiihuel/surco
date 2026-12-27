#!/usr/bin/env bash
# On a Mac with Xcode and Rust, builds the app for macOS and opens it. For the others:
#   --simulator  in an iPhone of the simulator, which has no FairPlay: only --demo sounds there
#   --iphone     for a phone or an iPad, signed by the team in TEAM; prints where it is
#   --unsigned   that one without a signature, which .github/testflight.py puts; BUILD is its number
#   --demo       with an engine that makes everything up: no network, account or sound
# MORPHGLASS is where its checkout is.
set -euo pipefail
cd "$(dirname "$0")/.."
kind=macos demo=OFF signed=true
for arg in "$@"; do
    case $arg in
        --simulator) kind=simulator ;;
        --iphone) kind=iphone ;;
        --unsigned) signed=false ;;
        --demo) demo=ON ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done
build=.build/$kind
options=(-S . -B "$build" -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64
    -DMUSIC_MORPHGLASS="${MORPHGLASS:-$PWD/../UIKit-components}" -DMUSIC_DEMO=$demo)
jobs=$(sysctl -n hw.ncpu)
case $kind in
    macos)
        cmake "${options[@]}" -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0
        cmake --build "$build" --target Music --parallel "$jobs"
        open "$build/Surco.app"
        ;;
    simulator)
        rustup target add aarch64-apple-ios-sim
        cmake "${options[@]}" -DCMAKE_SYSTEM_NAME=iOS -DCMAKE_OSX_SYSROOT=iphonesimulator -DCMAKE_OSX_DEPLOYMENT_TARGET=16.0
        cmake --build "$build" --target Music --parallel "$jobs"
        xcrun simctl bootstatus booted 2> /dev/null || {
            xcrun simctl boot "$(xcrun simctl list devices available | grep -o 'iPhone.*([0-9A-F-]*)' | tail -1 | grep -oE '[0-9A-F-]{36}')"
            # From Xcode 27 on it is Device Hub.
            open -a Simulator 2> /dev/null || open -b com.apple.dt.Devices
        }
        xcrun simctl install booted "$build/Surco.app"
        xcrun simctl launch booted io.github.niiihuel.surco
        ;;
    iphone)
        rustup target add aarch64-apple-ios
        if $signed; then
            options+=(-DCMAKE_XCODE_ATTRIBUTE_CODE_SIGN_STYLE=Automatic
                -DCMAKE_XCODE_ATTRIBUTE_DEVELOPMENT_TEAM="${TEAM:?the ten letters of your team at developer.apple.com}")
        else
            options+=(-DCMAKE_XCODE_ATTRIBUTE_CODE_SIGNING_ALLOWED=NO)
        fi
        cmake -G Xcode "${options[@]}" -DCMAKE_SYSTEM_NAME=iOS -DCMAKE_OSX_DEPLOYMENT_TARGET=16.0 -DMUSIC_BUILD="${BUILD:-1}"
        cmake --build "$build" --target Music --config Release -- -allowProvisioningUpdates -quiet
        echo "$PWD/$build/Release-iphoneos/Surco.app"
        ;;
esac
