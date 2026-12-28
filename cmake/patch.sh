#!/bin/sh
# Gives the checkout of Morphglass in $1, and its engine, what Surco needs and they do not have yet.
set -e
here=$(cd "$(dirname "$0")" && pwd)
once() {
    git -C "$1" apply --reverse --check "$2" 2> /dev/null || git -C "$1" apply "$2"
}
# shortcut: without it a page or a row of covers that is at its end can take no touch any more, on screens of 1.5, 2.625
# or 3 pixels a point; the small tab bar opens only at the top, and not on the way up; Android's keyboard comes back at
# any touch; a menu draws its glass twice while it is large and closing; a menu or an alert ends the search that it
# comes out of; a row that is held loses the ends of its background; and a menu opens without a click under the finger;
# remove it when Morphglass has them.
once "$1" "$here/Morphglass.patch"
# shortcut: without it the glass loses its corners on an Adreno, and neither scrolling nor the glass keeps up with 120 Hz
# there; remove it when Morphglass has a Lightmorph with them.
python3 "$1/script/fetch_lightmorph.py"
once "$1/External/Lightmorph" "$here/Lightmorph.patch"
