#!/usr/bin/env python3
"""Writes the symbols that Morphglass lacks, from Phosphor's icons (MIT License), as its own are made. And the marks of the
services, from Simple Icons (CC0) and svgl (MIT License), which has neither Deezer's nor Qobuz's.

    symbols.py <checkout of Morphglass> <checkout of https://github.com/phosphor-icons/core>
               <checkout of https://github.com/simple-icons/simple-icons> <checkout of https://github.com/pheralb/svgl>
"""
import json
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(pathlib.Path(sys.argv[1]) / "script/resources"))
import import_phosphor  # noqa: E402

# Each one's icon, whether it is the filled one, and its size.
import_phosphor.SYMBOLS = {
    "music.note": ("music-note", True, 1),
    "music.mic": ("microphone-stage", False, 1),
    "quote.bubble": ("chat-centered-text", False, 1),
    "quotes": ("quotes", True, 1),
    "translate": ("translate", False, 1),
    "infinity": ("infinity", False, 1),
    "plus.circle": ("plus-circle", False, 1),
    "arrow.down.circle": ("arrow-circle-down", False, 1),
    "text.badge.plus": ("list-plus", False, 1),
    "text.line.first.and.arrowtriangle.forward": ("rows-plus-top", False, 1),
    "text.line.last.and.arrowtriangle.forward": ("rows-plus-bottom", False, 1),
    "repeat": ("repeat", False, 1),
    "repeat.1": ("repeat-once", False, 1),
    "shuffle": ("shuffle", False, 1),
    "person.crop.circle.badge.plus": ("user-plus", False, 1),
    "laptopcomputer": ("laptop", False, 1),
    # The marks of where something is shared.
    "whatsapp": ("whatsapp-logo", False, 1),
    "telegram": ("telegram-logo", False, 1),
    "x.logo": ("x-logo", False, 1),
    "facebook": ("facebook-logo", False, 1),
}
import_phosphor.FILLED = {}
images = json.loads((HERE / "System.json").read_text())["images"]
(HERE / "System.json").write_text(json.dumps({"images": images, "symbols": []}))
services = {
    "deezer": (pathlib.Path(sys.argv[3]) / "icons/deezer.svg", 24, "Simple Icons"),
    "spotify": (pathlib.Path(sys.argv[4]) / "static/library/spotify.svg", 256, "svgl"),
    "apple-music": (pathlib.Path(sys.argv[4]) / "static/library/apple-music-icon.svg", 361, "svgl"),
    "tidal": (pathlib.Path(sys.argv[4]) / "static/library/tidal_dark.svg", 10010, "svgl"),
    "qobuz": (None, 160, "Drawn after dashboard-icons"),
}
sys.argv = [sys.argv[0], sys.argv[2], "--output", str(HERE / "Symbols")]
import_phosphor.main()


def shapes(path):
    """The shapes of a path, with the corners of each."""
    for shape in re.findall(r"M[^M]*", path):
        numbers = [float(number) for number in re.findall(r"-?[0-9.]+", shape)]
        xs, ys = numbers[::2], numbers[1::2]
        yield shape, (min(xs), min(ys), max(xs), max(ys))


# Quotes in place of the lines of text within the bubble.
bubble_file, quotes_file = (HERE / f"Symbols/{name}.json" for name in ("quote.bubble", "quotes"))
bubble, quotes = (json.loads(file.read_text()) for file in (bubble_file, quotes_file))
# A filled icon is the same in every weight.
by_scale = {marks["scale"]: marks for marks in quotes["variants"]}
for variant in bubble["variants"]:
    marks = by_scale[variant["scale"]]
    layer = variant["layers"][0]
    size = lambda shape: (shape[1][2] - shape[1][0]) * (shape[1][3] - shape[1][1])  # noqa: E731
    outline = sorted(shapes(layer["path"]), key=size, reverse=True)[:2]
    left, bottom, right, top = outline[1][1]
    path = marks["layers"][0]["path"]
    boxes = [box for _, box in shapes(path)]
    middle = [(min(b[i] for b in boxes) + max(b[i + 2] for b in boxes)) / 2 for i in (0, 1)]
    # The tail is not part of its middle.
    center = [(left + right) / 2, top - (top - bottom) * 0.44 if top > bottom else top]
    scale = (right - left) * 0.52 / (max(b[2] for b in boxes) - min(b[0] for b in boxes))
    move = lambda pair: " ".join(  # noqa: E731
        f"{center[i] + (float(value) - middle[i]) * scale:.4f}" for i, value in enumerate(pair.group().split())
    )
    layer["path"] = " ".join(shape.strip() for shape, _ in outline) + " " + re.sub(r"-?[0-9.]+ -?[0-9.]+", move, path)
bubble["source"] = "Phosphor Icons, chat-centered-text and quotes"
bubble_file.write_text(json.dumps(bubble, indent=2) + "\n")
quotes_file.unlink()
catalog = json.loads((HERE / "System.json").read_text())
catalog["symbols"].remove("quotes")



def record():
    """Qobuz's: a record of three rings, whose tail is the one of its Q. The other icon only has the lines of it."""
    circle = lambda r, turn: f"M{80 - r} 80A{r} {r} 0 0 {turn} {80 + r} 80A{r} {r} 0 0 {turn} {80 - r} 80Z"  # noqa: E731
    rings = "".join(circle(r + 4, 1) + circle(r - 4, 0) for r in (76, 54, 21))
    return rings + circle(5, 1) + "M109.4 101L151.4 142.6L142.8 151.2L101 109.4Z"


# Each fills its square, and Phosphor's circles one of 208 with its middle at 128.
for name, (file, side, source) in services.items():
    # Apple Music's is a square and a note, which is cut out of it.
    outline = " ".join(re.findall(r'<path d="([^"]+)"', file.read_text())) if file else record()
    path = [(command, tuple(value * 208 / side + 24 for value in values)) for command, values in import_phosphor.parse(outline)]
    if name == "tidal":
        # Its picture is upside down, and not as tall as it is wide.
        middle = 3335 * 208 / side + 24
        path = [(c, tuple(128 + middle - v if at % 2 else v for at, v in enumerate(values))) for c, values in path]
    variants = [import_phosphor.variant([path], "regular", scale, 1, import_phosphor.ROOM) for scale in import_phosphor.SCALES]
    for variant in variants:
        variant["layers"][0]["fillRule"] = "evenOdd" if name == "apple-music" else "nonZero"
    mark = {"name": name, "source": f"{source}, {name}", "variants": variants}
    (HERE / f"Symbols/{name}.json").write_text(json.dumps(mark, separators=(",", ":")) + "\n")
    catalog["symbols"] = sorted([*catalog["symbols"], name])
(HERE / "System.json").write_text(json.dumps(catalog, indent=2) + "\n")
