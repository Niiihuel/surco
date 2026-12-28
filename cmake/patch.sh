#!/bin/sh
# Gives the checkout of Morphglass in $1 what Surco needs and it does not have yet.
set -e
here=$(cd "$(dirname "$0")" && pwd)
# shortcut: without it a page or a row of covers that is at its end can take no touch any more, on screens of 1.5, 2.625
# or 3 pixels a point; the names of the tabs at the top vanish on some of them; what a controller asks for as its size
# changes comes to its view one change late; and the buttons of a form are blue; remove it when Morphglass has them.
git -C "$1" apply --reverse --check "$here/Morphglass.patch" 2> /dev/null || git -C "$1" apply "$here/Morphglass.patch"
