# Surco desktop design rules

Measured values come from the installed Spotify client; see
[docs/spotify-desktop-rea.md](docs/spotify-desktop-rea.md).

## Images never have square corners

Every image (cover, artist photo, banner, thumbnail, video frame) is rounded:

- Covers, cards, banners and the artist "About" photo: 8 px (`encore::RADIUS_XL`,
  the panel radius) or the radius of the card that holds them.
- Small list thumbnails: 4 px.
- Artists and avatars: fully round.

GPUI does not clip children to a parent's `.rounded()`. A rounded card with an
`img()` inside still paints the image with square corners, so put the radius on
the `img()` itself, and on any gradient or overlay that touches its edge
(`rounded_b`/`rounded_t`).

## Type

- Section titles ("Discography", "About", "Watch more from …"): 24 px bold.
- Sticky page header title: 24 px bold, next to a 48 px play button.
- "Show all": 14 px bold `#b3b3b3`, white and underlined on hover.
- Filter chips: 14 px, 32 px tall, 12 px side padding, fully round.

## Motion

- The sticky page header fades in and out over 0.3 s once the page's actions
  scroll away. It never pops in.
- The lyrics scroll area darkens its top 120 px over 0.8 s once it leaves the top.

## Wrapped

Home opens an annual landing page with a story button, a year picker and direct
links to the chapters available in the listening history. Phones lay out the
chapter cards in a two-row horizontal rail. Desktop wraps them into a grid.
Closing the story returns to the selected year. Each chapter has one focal
point. The understated footer carries the timer and navigation.

The spectral fields map procedural intensity to a colour ramp in small, cached
frames. Keep the center dark enough for copy and reserve the brightest bands
for the edges. Pause the field with the story and use a single frame for
reduced motion. Album sleeves and artist cards respond to drag independently
of the vertical chapter gesture. [Wrapped ’26 Study](https://wrapped.dhaiwat.com/)

Home and period filters use the same 32 px pills and 48 px touch targets.
Wrapped uses the app's dark surfaces, round icon controls and light primary
actions. Artwork uses the shared corner radii and artist portraits are circular.

The artist pack is printed on reflective foil with a sealed seam at each
end and a separate tear strip. The cards use a lighter editorial surface
with a circular portrait, ranking and listening statistics.

The first song teaches the swipe once: the page dims, a hand presses (a disc, then a ring),
drags the whole page up and lets it spring back, in a 3.2 s loop until the listener moves on. The artist pack reuses the same finger: it
presses the tear strip and pulls it open a little, until the listener grabs the pack.

Sheets draw their handle over the body, so a drawer's glow can start at the sheet's edge. A
glow carries the sheet's top radius itself, because GPUI does not clip children to it.
