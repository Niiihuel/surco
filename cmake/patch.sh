#!/bin/sh
# Gives the checkout of Morphglass in $1 what Surco needs and it does not have yet.
set -e
here=$(cd "$(dirname "$0")" && pwd)
# shortcut: without it a page or a row of covers that is at its end can take no touch any more, on screens of 1.5, 2.625
# or 3 pixels a point; the small tab bar opens only at the top, and not on the way up; a menu or an alert ends the search
# that it comes out of; a row that is held loses the ends of its background; a menu opens without a click under the
# finger; the welcome stays halfway if its greeting changes during the swipe; the clock is dark over
# a dark page; a sheet opens under the menu that it comes out of; and a drag takes the player to the sides too; remove it when Morphglass has them.
git -C "$1" apply --reverse --check "$here/Morphglass.patch" 2> /dev/null || git -C "$1" apply "$here/Morphglass.patch"
