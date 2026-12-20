"""Render the original split-X insignia and angular eight-letter logotype."""

from pathlib import Path
from PIL import Image, ImageDraw

assets = Path(__file__).resolve().parents[1] / "assets"
assets.mkdir(exist_ok=True)
RED, WHITE = "#f12138", "#fff9f4"
canvas = Image.new("RGBA", (1024, 1024))
draw = ImageDraw.Draw(canvas)
draw.ellipse((18, 18, 1005, 1005), fill=RED)
draw.ellipse((94, 94, 929, 929), fill="#07080a")
for sign in (1, -1):
    for side in (1, -1):
        draw.polygon(
            [
                (512 + x * side, 512 + y * sign)
                for x, y in [(0, 4), (0, 123), (90, 258), (232, 304), (76, 22), (46, 0)]
            ],
            fill=WHITE,
        )
draw.polygon([(512, 445), (562, 512), (512, 579), (462, 512)], fill=RED)
canvas.save(
    assets / "xenolink.ico",
    sizes=[(i, i) for i in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]],
)
canvas.resize((256, 256), Image.Resampling.LANCZOS).save(assets / "mark.png")

# Strokes in a 12 x 20 cell. Broken joints mimic a segmented display.
letters = {
    "X": [(0, 0, 5, 9), (12, 0, 7, 9), (0, 20, 5, 11), (12, 20, 7, 11)],
    "E": [
        (0, 0, 0, 9),
        (0, 11, 0, 20),
        (2, 0, 12, 0),
        (2, 10, 10, 10),
        (2, 20, 12, 20),
    ],
    "N": [(0, 20, 0, 1), (2, 2, 10, 18), (12, 19, 12, 0)],
    "O": [
        (0, 5, 5, 0),
        (7, 0, 12, 5),
        (12, 7, 12, 14),
        (12, 16, 7, 20),
        (5, 20, 0, 16),
        (0, 14, 0, 7),
    ],
    "L": [(0, 0, 0, 14), (0, 16, 4, 20, 12, 20)],
    "I": [(6, 0, 6, 8), (6, 11, 6, 20), (1, 0, 4, 0), (8, 20, 11, 20)],
    "K": [(0, 0, 0, 20), (2, 10, 12, 0), (5, 12, 12, 20)],
}
im = Image.new("RGBA", (8 * 18 * 8, 26 * 8))
d = ImageDraw.Draw(im)
for i, ch in enumerate("XENOLINK"):
    for line in letters[ch]:
        d.line(
            [
                ((3 + 18 * i + x) * 8, (3 + y) * 8)
                for x, y in zip(line[::2], line[1::2])
            ],
            fill=WHITE if i < 4 else "#ff5361",
            width=22,
        )
im.resize((432, 78), Image.Resampling.LANCZOS).save(assets / "wordmark.png")
