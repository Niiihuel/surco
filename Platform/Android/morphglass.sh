#!/usr/bin/env bash
# Puts the Morphglass that this version of the app is built with into the folder it is given, for build.sh.
set -euo pipefail
here=$(cd "$(dirname "$0")/../.." && pwd)
git clone -q https://github.com/Niiihuel/Morphglass.git "$1"
git -C "$1" checkout -q "$(cat "$here/cmake/Morphglass.commit")"
git -C "$1" apply "$here/cmake/Morphglass.patch"
