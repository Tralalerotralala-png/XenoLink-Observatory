"""Render the Yautja-inspired XenoLink segmented alien emblem and wordmark."""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

assets = Path(__file__).resolve().parents[1] / "assets"
assets.mkdir(exist_ok=True)

BG = (0, 0, 0, 255)
CORE_RED = (255, 16, 20, 255)
HOT_CORE = (255, 102, 82, 255)
BLOOM_INNER = (255, 8, 12, 195)
BLOOM_OUTER = (195, 0, 14, 130)
DIM_TRACE = (145, 10, 14, 185)


def shorten(x1, y1, x2, y2, gap_start, gap_end):
    dx, dy = x2 - x1, y2 - y1
    length = (dx * dx + dy * dy) ** 0.5
    if length < 1e-3:
        return x1, y1, x2, y2
    max_trim = max(0.0, (length - 4.0) * 0.45)
    gs = min(gap_start, max_trim)
    ge = min(gap_end, max_trim)
    ux, uy = dx / length, dy / length
    return x1 + ux * gs, y1 + uy * gs, x2 - ux * ge, y2 - uy * ge


def apply_auto_gaps(segments, joint_gap, free_gap=0.0, tol=6.0):
    """Apply crisp gaps only at shared vertices so open blade tips stay full-length."""
    pts = []
    for x1, y1, x2, y2 in segments:
        pts.append((x1, y1))
        pts.append((x2, y2))

    def is_shared(idx, px, py):
        for j, (qx, qy) in enumerate(pts):
            if j == idx:
                continue
            if (px - qx) ** 2 + (py - qy) ** 2 <= tol * tol:
                return True
        return False

    out = []
    for i, (x1, y1, x2, y2) in enumerate(segments):
        g1 = joint_gap if is_shared(i * 2, x1, y1) else free_gap
        g2 = joint_gap if is_shared(i * 2 + 1, x2, y2) else free_gap
        out.append(shorten(x1, y1, x2, y2, g1, g2))
    return out


def draw_blade_segment(draw, x1, y1, x2, y2, width, color, tip_ratio=1.35):
    """Draw a razor-beveled laser-blade segment echoing Yautja carved glyphs."""
    dx, dy = x2 - x1, y2 - y1
    length = (dx * dx + dy * dy) ** 0.5
    if length < 0.5:
        return
    ux, uy = dx / length, dy / length
    nx, ny = -uy, ux
    hw = width * 0.5
    tip = min(hw * tip_ratio, length * 0.34)
    pts = [
        (x1, y1),
        (x1 + ux * tip + nx * hw, y1 + uy * tip + ny * hw),
        (x2 - ux * tip + nx * hw, y2 - uy * tip + ny * hw),
        (x2, y2),
        (x2 - ux * tip - nx * hw, y2 - uy * tip - ny * hw),
        (x1 + ux * tip - nx * hw, y1 + uy * tip - ny * hw),
    ]
    draw.polygon(pts, fill=color)


def render_alien_segments(
    size,
    segments,
    stroke,
    gap,
    glow_radius,
    accent_segments=(),
    accent_stroke=None,
    bg=True,
    ss=2,
    tip_ratio=1.35,
):
    """Render supersampled glowing red Yautja-style blade segments on obsidian black."""
    w, h = size
    sw, sh = w * ss, h * ss
    base = Image.new("RGBA", (sw, sh), BG if bg else (0, 0, 0, 0))
    outer_glow = Image.new("RGBA", (sw, sh), (0, 0, 0, 0))
    inner_glow = Image.new("RGBA", (sw, sh), (0, 0, 0, 0))
    core_layer = Image.new("RGBA", (sw, sh), (0, 0, 0, 0))
    hot_layer = Image.new("RGBA", (sw, sh), (0, 0, 0, 0))

    og = ImageDraw.Draw(outer_glow)
    ig = ImageDraw.Draw(inner_glow)
    cd = ImageDraw.Draw(core_layer)
    hd = ImageDraw.Draw(hot_layer)

    main_ss = [(x1 * ss, y1 * ss, x2 * ss, y2 * ss) for (x1, y1, x2, y2) in segments]
    trimmed = apply_auto_gaps(main_ss, gap * ss, free_gap=0.0, tol=7.5 * ss)
    for x1, y1, x2, y2 in trimmed:
        draw_blade_segment(og, x1, y1, x2, y2, stroke * ss * 1.52, BLOOM_OUTER, tip_ratio)
        draw_blade_segment(ig, x1, y1, x2, y2, stroke * ss * 1.14, BLOOM_INNER, tip_ratio)
        draw_blade_segment(cd, x1, y1, x2, y2, stroke * ss, CORE_RED, tip_ratio)
        draw_blade_segment(hd, x1, y1, x2, y2, stroke * ss * 0.28, HOT_CORE, tip_ratio)

    if accent_segments:
        a_stroke = (accent_stroke if accent_stroke is not None else stroke * 0.34) * ss
        acc_ss = [
            (x1 * ss, y1 * ss, x2 * ss, y2 * ss) for (x1, y1, x2, y2) in accent_segments
        ]
        acc_trimmed = apply_auto_gaps(acc_ss, gap * 0.55 * ss, free_gap=0.0, tol=7.0 * ss)
        for sx1, sy1, sx2, sy2 in acc_trimmed:
            draw_blade_segment(og, sx1, sy1, sx2, sy2, a_stroke * 1.75, (155, 0, 12, 110), tip_ratio)
            draw_blade_segment(cd, sx1, sy1, sx2, sy2, a_stroke, DIM_TRACE, tip_ratio)

    out = Image.alpha_composite(base, outer_glow.filter(ImageFilter.GaussianBlur(glow_radius * ss)))
    out = Image.alpha_composite(
        out, inner_glow.filter(ImageFilter.GaussianBlur(max(2, glow_radius * 0.30 * ss)))
    )
    out = Image.alpha_composite(out, core_layer)
    out = Image.alpha_composite(out, hot_layer)
    return out.resize((w, h), Image.Resampling.LANCZOS)


def blade_polygon_svg(x1, y1, x2, y2, width, tip_ratio=1.35):
    dx, dy = x2 - x1, y2 - y1
    length = (dx * dx + dy * dy) ** 0.5
    if length < 0.5:
        return None
    ux, uy = dx / length, dy / length
    nx, ny = -uy, ux
    hw = width * 0.5
    tip = min(hw * tip_ratio, length * 0.34)
    pts = [
        (x1, y1),
        (x1 + ux * tip + nx * hw, y1 + uy * tip + ny * hw),
        (x2 - ux * tip + nx * hw, y2 - uy * tip + ny * hw),
        (x2, y2),
        (x2 - ux * tip - nx * hw, y2 - uy * tip - ny * hw),
        (x1 + ux * tip - nx * hw, y1 + uy * tip - ny * hw),
    ]
    return " ".join(f"{px:.1f},{py:.1f}" for px, py in pts)


def write_svg(path, w, h, segments, stroke, gap, accent_segments=(), accent_stroke=None, tip_ratio=1.35):
    trimmed = apply_auto_gaps(segments, gap, free_gap=0.0, tol=7.5)
    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">',
        "  <defs>",
        '    <filter id="glow-outer" x="-30%" y="-30%" width="160%" height="160%">',
        '      <feGaussianBlur stdDeviation="12" result="b1"/>',
        '      <feGaussianBlur stdDeviation="4" in="SourceGraphic" result="b2"/>',
        '      <feMerge><feMergeNode in="b1"/><feMergeNode in="b2"/><feMergeNode in="SourceGraphic"/></feMerge>',
        "    </filter>",
        "  </defs>",
        f'  <rect width="{w}" height="{h}" fill="#000000"/>',
    ]
    if accent_segments:
        a_stroke = accent_stroke if accent_stroke is not None else stroke * 0.34
        acc_trimmed = apply_auto_gaps(accent_segments, gap * 0.55, free_gap=0.0, tol=7.0)
        lines.append('  <g fill="#910a0e" opacity="0.74">')
        for x1, y1, x2, y2 in acc_trimmed:
            poly = blade_polygon_svg(x1, y1, x2, y2, a_stroke, tip_ratio)
            if poly:
                lines.append(f'    <polygon points="{poly}"/>')
        lines.append("  </g>")
    lines.append('  <g fill="#ff1014" filter="url(#glow-outer)">')
    for x1, y1, x2, y2 in trimmed:
        poly = blade_polygon_svg(x1, y1, x2, y2, stroke, tip_ratio)
        if poly:
            lines.append(f'    <polygon points="{poly}"/>')
    lines.append("  </g>")
    lines.append('  <g fill="#ff6652" opacity="0.75">')
    for x1, y1, x2, y2 in trimmed:
        poly = blade_polygon_svg(x1, y1, x2, y2, stroke * 0.28, tip_ratio)
        if poly:
            lines.append(f'    <polygon points="{poly}"/>')
    lines.append("  </g>")
    lines.append("</svg>")
    path.write_text("\n".join(lines) + "\n", encoding="utf8")


# =============================================================================
# EMBLEM (mark.png, mark.svg, xenolink.ico)
# Symmetrical Yautja-inspired crimson alien sigil built strictly from razor
# blade segments with detached chevron forks and reticle corner brackets.
# =============================================================================
MARK_W, MARK_H = 1024, 1024
U = 84.0
CX, CY = MARK_W / 2.0, MARK_H / 2.0


def mpt(gx, gy):
    return (CX + gx * U, CY + gy * U)


def mseg(x1, y1, x2, y2):
    a = mpt(x1, y1)
    b = mpt(x2, y2)
    return (a[0], a[1], b[0], b[1])


mark_segments = [
    # Central hollow alien diamond core
    mseg(0.0, -1.55, -1.55, 0.0),
    mseg(0.0, -1.55, 1.55, 0.0),
    mseg(-1.55, 0.0, 0.0, 1.55),
    mseg(1.55, 0.0, 0.0, 1.55),
    # Four outer diagonal X-blades
    mseg(-1.60, -1.60, -3.50, -3.50),
    mseg(1.60, -1.60, 3.50, -3.50),
    mseg(-1.60, 1.60, -3.50, 3.50),
    mseg(1.60, 1.60, 3.50, 3.50),
    # Upper & lower forked Y-crown/tail prongs
    mseg(0.0, -1.55, 0.0, -4.35),
    mseg(0.0, 1.55, 0.0, 4.35),
    mseg(-1.82, -4.25, -0.44, -2.87),
    mseg(1.82, -4.25, 0.44, -2.87),
    mseg(-1.82, 4.25, -0.44, 2.87),
    mseg(1.82, 4.25, 0.44, 2.87),
    # Left & right horizontal wing bars with detached V-spurs
    mseg(-1.55, 0.0, -4.35, 0.0),
    mseg(1.55, 0.0, 4.35, 0.0),
    mseg(-4.25, -1.82, -2.87, -0.44),
    mseg(-4.25, 1.82, -2.87, 0.44),
    mseg(4.25, -1.82, 2.87, -0.44),
    mseg(4.25, 1.82, 2.87, 0.44),
]

mark_accents = [
    mseg(-4.95, -3.55, -4.95, -4.95),
    mseg(-4.95, -4.95, -3.55, -4.95),
    mseg(4.95, -3.55, 4.95, -4.95),
    mseg(4.95, -4.95, 3.55, -4.95),
    mseg(-4.95, 3.55, -4.95, 4.95),
    mseg(-4.95, 4.95, -3.55, 4.95),
    mseg(4.95, 3.55, 4.95, 4.95),
    mseg(4.95, 4.95, 3.55, 4.95),
]

mark_img = render_alien_segments(
    (MARK_W, MARK_H),
    mark_segments,
    stroke=34.0,
    gap=17.5,
    glow_radius=24,
    accent_segments=mark_accents,
    accent_stroke=14.0,
    bg=True,
    ss=2,
)
mark_img.resize((512, 512), Image.Resampling.LANCZOS).save(assets / "mark.png")
mark_img.save(
    assets / "xenolink.ico",
    sizes=[(i, i) for i in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)],
)
write_svg(
    assets / "mark.svg",
    MARK_W,
    MARK_H,
    mark_segments,
    stroke=34.0,
    gap=17.5,
    accent_segments=mark_accents,
    accent_stroke=14.0,
)

# =============================================================================
# WORDMARK (wordmark.png, wordmark.svg)
# Redesigned Yautja-alphabet-inspired alien blade typography spelling XEN0LINK.
# Moves away from boxy 7-segment clock lines toward steep raked spears, forked
# Predator chevrons, diamond/pointed apexes, and razor-tapered terminals.
# Completely removes the stubby upturned hook on 'L' — replaced with a sleek
# Yautja spear spine + top crown tick + razor-swept horizontal blade foot.
# Cell coordinates: x in [0..11], y in [0..20].
# =============================================================================
GLYPHS = {
    # Twin intersecting predator blades with sharp V-crown notch & open waist
    "X": [
        (0.0, 0.0, 4.2, 8.8),
        (10.6, 0.0, 6.4, 8.8),
        (0.0, 20.0, 4.2, 11.2),
        (10.6, 20.0, 6.4, 11.2),
        # Central floating laser bar echoing Yautja countdown runes
        (3.4, 10.0, 7.2, 10.0),
    ],
    # Raked alien chevron spine + aggressive fang-swept arms + detached center shard
    "E": [
        (2.8, 0.0, 0.0, 9.2),
        (0.0, 10.8, 2.8, 20.0),
        (2.8, 0.0, 10.4, 0.0),
        (2.8, 20.0, 10.4, 20.0),
        (2.2, 10.0, 8.6, 10.0),
        # Angular top/bottom Yautja slash tips
        (10.4, 0.0, 9.0, 3.0),
        (10.4, 20.0, 9.0, 17.0),
    ],
    # Sharp raked twin-spear N with clean split diagonal slash (no stub dots)
    "N": [
        (0.4, 20.0, 0.4, 10.8),
        (0.4, 9.2, 0.4, 0.0),
        (0.4, 0.0, 5.0, 9.0),
        (5.8, 11.0, 10.4, 20.0),
        (10.4, 20.0, 10.4, 10.8),
        (10.4, 9.2, 10.4, 0.0),
    ],
    # Pointed Yautja diamond-hexagonal zero with fierce diagonal slash
    "0": [
        (5.3, 0.0, 0.4, 6.2),
        (5.3, 0.0, 10.2, 6.2),
        (0.4, 6.2, 0.4, 13.8),
        (10.2, 6.2, 10.2, 13.8),
        (0.4, 13.8, 5.3, 20.0),
        (10.2, 13.8, 5.3, 20.0),
        (2.4, 13.8, 8.2, 6.2),
    ],
    # Redesigned alien Yautja 'L': clean tall split spear spine + sharp crown
    # barb + crisp horizontal razor blade foot — zero stub dots, zero hook!
    "L": [
        (1.0, 0.0, 1.0, 9.4),
        (1.0, 10.6, 1.0, 20.0),
        (1.0, 0.0, 4.6, 2.8),
        (1.0, 20.0, 10.2, 20.0),
    ],
    # Tall Yautja gauntlet rune 'I': split blade spine + sharp angled V-serifs
    "I": [
        (4.5, 0.6, 4.5, 9.2),
        (4.5, 10.8, 4.5, 19.4),
        (0.5, 2.2, 4.5, 0.0),
        (4.5, 0.0, 8.5, 2.2),
        (0.5, 17.8, 4.5, 20.0),
        (4.5, 20.0, 8.5, 17.8),
    ],
    # Aggressive mandible 'K': split spear spine + detached twin angled claw blades
    "K": [
        (0.6, 0.0, 0.6, 9.2),
        (0.6, 10.8, 0.6, 20.0),
        (2.2, 9.2, 10.4, 0.0),
        (2.2, 10.8, 10.4, 20.0),
    ],
}

WORD = "XEN0LINK"
SCALE = 8.4
GLYPH_W = {
    "I": 9.0,
    "L": 10.2,
}
GLYPH_GAP = 4.2
PAD_X = 92.0
PAD_Y = 72.0

total_units = sum(GLYPH_W.get(ch, 10.6) for ch in WORD) + GLYPH_GAP * (len(WORD) - 1)
wm_w = int(round(PAD_X * 2 + total_units * SCALE))
wm_h = int(round(PAD_Y * 2 + 20.0 * SCALE))

wm_segments = []
cursor = 0.0
for ch in WORD:
    ox = PAD_X + cursor * SCALE
    oy = PAD_Y
    for x1, y1, x2, y2 in GLYPHS[ch]:
        wm_segments.append(
            (ox + x1 * SCALE, oy + y1 * SCALE, ox + x2 * SCALE, oy + y2 * SCALE)
        )
    cursor += GLYPH_W.get(ch, 10.6) + GLYPH_GAP

# Sleek Yautja gauntlet framing brackets + asymmetric telemetry rails
wm_accents = [
    (30, PAD_Y - 12, 54, PAD_Y - 34),
    (30, PAD_Y - 12, 30, PAD_Y + 50),
    (30, wm_h - PAD_Y + 12, 54, wm_h - PAD_Y + 34),
    (30, wm_h - PAD_Y + 12, 30, wm_h - PAD_Y - 50),
    (wm_w - 30, PAD_Y - 12, wm_w - 54, PAD_Y - 34),
    (wm_w - 30, PAD_Y - 12, wm_w - 30, PAD_Y + 50),
    (wm_w - 30, wm_h - PAD_Y + 12, wm_w - 54, wm_h - PAD_Y + 34),
    (wm_w - 30, wm_h - PAD_Y + 12, wm_w - 30, wm_h - PAD_Y - 50),
    (PAD_X, 24, wm_w * 0.34, 24),
    (wm_w * 0.48, 24, wm_w * 0.52, 24),
    (wm_w * 0.66, 24, wm_w - PAD_X, 24),
    (PAD_X, wm_h - 24, wm_w * 0.34, wm_h - 24),
    (wm_w * 0.48, wm_h - 24, wm_w * 0.52, wm_h - 24),
    (wm_w * 0.66, wm_h - 24, wm_w - PAD_X, wm_h - 24),
]

wm_img = render_alien_segments(
    (wm_w, wm_h),
    wm_segments,
    stroke=10.8,
    gap=5.6,
    glow_radius=10,
    accent_segments=wm_accents,
    accent_stroke=3.2,
    bg=True,
    ss=2,
    tip_ratio=1.55,
)
wm_img.save(assets / "wordmark.png")
write_svg(
    assets / "wordmark.svg",
    wm_w,
    wm_h,
    wm_segments,
    stroke=10.8,
    gap=5.6,
    accent_segments=wm_accents,
    accent_stroke=3.2,
    tip_ratio=1.55,
)
print(
    f"Generated upgraded Yautja mark.png, mark.svg, xenolink.ico, wordmark.png ({wm_w}x{wm_h}), wordmark.svg"
)
