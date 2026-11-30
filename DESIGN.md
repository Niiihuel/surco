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
