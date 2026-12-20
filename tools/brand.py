"""Render the Yautja-inspired XenoLink segmented alien emblem and wordmark."""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

assets = Path(__file__).resolve().parents[1] / "assets"
assets.mkdir(exist_ok=True)

BG = (0, 0, 0, 255)
CORE_RED = (255, 16, 20, 255)
HOT_CORE = (255, 92, 74, 255)
BLOOM_INNER = (255, 8, 12, 185)
BLOOM_OUTER = (190, 0, 14, 125)
DIM_TRACE = (130, 8, 12, 175)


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


def draw_blade_segment(draw, x1, y1, x2, y2, width, color):
    """Draw a sleek beveled laser-blade segment echoing Yautja segmented glyphs."""
    dx, dy = x2 - x1, y2 - y1
    length = (dx * dx + dy * dy) ** 0.5
    if length < 0.5:
        return
    ux, uy = dx / length, dy / length
    nx, ny = -uy, ux
    hw = width * 0.5
    tip = min(hw * 1.15, length * 0.30)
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
    trimmed = apply_auto_gaps(main_ss, gap * ss, free_gap=0.0, tol=9.0 * ss)
    for x1, y1, x2, y2 in trimmed:
        draw_blade_segment(og, x1, y1, x2, y2, stroke * ss * 1.48, BLOOM_OUTER)
        draw_blade_segment(ig, x1, y1, x2, y2, stroke * ss * 1.12, BLOOM_INNER)
        draw_blade_segment(cd, x1, y1, x2, y2, stroke * ss, CORE_RED)
        draw_blade_segment(hd, x1, y1, x2, y2, stroke * ss * 0.28, HOT_CORE)

    if accent_segments:
        a_stroke = (accent_stroke if accent_stroke is not None else stroke * 0.36) * ss
        acc_ss = [
            (x1 * ss, y1 * ss, x2 * ss, y2 * ss) for (x1, y1, x2, y2) in accent_segments
        ]
        acc_trimmed = apply_auto_gaps(acc_ss, gap * 0.6 * ss, free_gap=0.0, tol=8.0 * ss)
        for sx1, sy1, sx2, sy2 in acc_trimmed:
            draw_blade_segment(og, sx1, sy1, sx2, sy2, a_stroke * 1.7, (150, 0, 10, 105))
            draw_blade_segment(cd, sx1, sy1, sx2, sy2, a_stroke, DIM_TRACE)

    out = Image.alpha_composite(base, outer_glow.filter(ImageFilter.GaussianBlur(glow_radius * ss)))
    out = Image.alpha_composite(
        out, inner_glow.filter(ImageFilter.GaussianBlur(max(2, glow_radius * 0.30 * ss)))
    )
    out = Image.alpha_composite(out, core_layer)
    out = Image.alpha_composite(out, hot_layer)
    return out.resize((w, h), Image.Resampling.LANCZOS)


def blade_polygon_svg(x1, y1, x2, y2, width):
    dx, dy = x2 - x1, y2 - y1
    length = (dx * dx + dy * dy) ** 0.5
    if length < 0.5:
        return None
    ux, uy = dx / length, dy / length
    nx, ny = -uy, ux
    hw = width * 0.5
    tip = min(hw * 1.15, length * 0.30)
    pts = [
        (x1, y1),
        (x1 + ux * tip + nx * hw, y1 + uy * tip + ny * hw),
        (x2 - ux * tip + nx * hw, y2 - uy * tip + ny * hw),
        (x2, y2),
        (x2 - ux * tip - nx * hw, y2 - uy * tip - ny * hw),
        (x1 + ux * tip - nx * hw, y1 + uy * tip - ny * hw),
    ]
    return " ".join(f"{px:.1f},{py:.1f}" for px, py in pts)


def write_svg(path, w, h, segments, stroke, gap, accent_segments=(), accent_stroke=None):
    trimmed = apply_auto_gaps(segments, gap, free_gap=0.0, tol=9.0)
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
        a_stroke = accent_stroke if accent_stroke is not None else stroke * 0.36
        acc_trimmed = apply_auto_gaps(accent_segments, gap * 0.6, free_gap=0.0, tol=8.0)
        lines.append('  <g fill="#82080c" opacity="0.72">')
        for x1, y1, x2, y2 in acc_trimmed:
            poly = blade_polygon_svg(x1, y1, x2, y2, a_stroke)
            if poly:
                lines.append(f'    <polygon points="{poly}"/>')
        lines.append("  </g>")
    lines.append('  <g fill="#ff1014" filter="url(#glow-outer)">')
    for x1, y1, x2, y2 in trimmed:
        poly = blade_polygon_svg(x1, y1, x2, y2, stroke)
        if poly:
            lines.append(f'    <polygon points="{poly}"/>')
    lines.append("  </g>")
    lines.append('  <g fill="#ff5c4a" opacity="0.72">')
    for x1, y1, x2, y2 in trimmed:
        poly = blade_polygon_svg(x1, y1, x2, y2, stroke * 0.28)
        if poly:
            lines.append(f'    <polygon points="{poly}"/>')
    lines.append("  </g>")
    lines.append("</svg>")
    path.write_text("\n".join(lines) + "\n", encoding="utf8")


# =============================================================================
# EMBLEM (mark.png, mark.svg, xenolink.ico)
# Pure Yautja-inspired symmetrical alien sigil built strictly from 0°/45°/90°
# razor-spaced crimson blade segments (resembling the stacked rune centerpiece
# and forked Y/X glyph grammar of the reference chart).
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
    # --- Central hollow alien diamond core ---
    mseg(0.0, -1.55, -1.55, 0.0),
    mseg(0.0, -1.55, 1.55, 0.0),
    mseg(-1.55, 0.0, 0.0, 1.55),
    mseg(1.55, 0.0, 0.0, 1.55),
    # --- Four outer diagonal X-blades (cleanly separated from core & tridents) ---
    mseg(-1.60, -1.60, -3.50, -3.50),
    mseg(1.60, -1.60, 3.50, -3.50),
    mseg(-1.60, 1.60, -3.50, 3.50),
    mseg(1.60, 1.60, 3.50, 3.50),
    # --- Upper & lower forked Y-crown/tail prongs (clean detached Yautja chevrons) ---
    mseg(0.0, -1.55, 0.0, -4.35),
    mseg(0.0, 1.55, 0.0, 4.35),
    mseg(-1.82, -4.25, -0.44, -2.87),
    mseg(1.82, -4.25, 0.44, -2.87),
    mseg(-1.82, 4.25, -0.44, 2.87),
    mseg(1.82, 4.25, 0.44, 2.87),
    # --- Left & right horizontal wing bars with clean detached V-spurs ---
    mseg(-1.55, 0.0, -4.35, 0.0),
    mseg(1.55, 0.0, 4.35, 0.0),
    mseg(-4.25, -1.82, -2.87, -0.44),
    mseg(-4.25, 1.82, -2.87, 0.44),
    mseg(4.25, -1.82, 2.87, -0.44),
    mseg(4.25, 1.82, 2.87, 0.44),
]

# Delicate angular corner reticle brackets framing the sigil (mirrors wordmark)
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
# Spells "XEN0LINK" — every glyph built strictly from sharp segmented 0°/45°/90°
# Yautja-inspired blade bars. Replaces '1' with an unmistakable alien segmented
# 'I' (split central spine + balanced split top/bottom horizontal blade serifs),
# and keeps the slashed octagonal digital-watch '0'. Auto-gaps keep every outer
# blade tip razor-sharp with zero stub dots.
# Cell coordinates: x in [0..10], y in [0..20].
# =============================================================================
GLYPHS = {
    "X": [
        (0, 0, 5, 10),
        (10, 0, 5, 10),
        (0, 20, 5, 10),
        (10, 20, 5, 10),
    ],
    "E": [
        # Beveled Yautja left corners matching '0', crisp split spine, floating center blade
        (0, 4.0, 4.0, 0),
        (4.0, 0, 10, 0),
        (0, 4.0, 0, 10),
        (0, 10, 0, 16.0),
        (0, 16.0, 4.0, 20),
        (4.0, 20, 10, 20),
        (1.6, 10, 8.2, 10),
    ],
    "N": [
        (0, 20, 0, 10),
        (0, 10, 0, 0),
        (0, 0, 5, 10),
        (5, 10, 10, 20),
        (10, 20, 10, 10),
        (10, 10, 10, 0),
    ],
    "0": [
        # Octagonal Yautja-cut zero with crisp diagonal slash
        (0, 4.0, 4.0, 0),
        (4.0, 0, 6.0, 0),
        (6.0, 0, 10, 4.0),
        (10, 4.0, 10, 16.0),
        (10, 16.0, 6.0, 20),
        (6.0, 20, 4.0, 20),
        (4.0, 20, 0, 16.0),
        (0, 16.0, 0, 4.0),
        (2.0, 14.0, 8.0, 6.0),
    ],
    "L": [
        (0, 0, 0, 10),
        (0, 10, 0, 16.0),
        (0, 16.0, 4.0, 20),
        (4.0, 20, 10, 20),
        (10, 20, 10, 15.6),
    ],
    "I": [
        # Clean alien segmented 'I': split vertical spine + full-width split caps
        (4.2, 0, 4.2, 10),
        (4.2, 10, 4.2, 20),
        (0.0, 0, 4.2, 0),
        (4.2, 0, 8.4, 0),
        (0.0, 20, 4.2, 20),
        (4.2, 20, 8.4, 20),
    ],
    "K": [
        (0, 0, 0, 10),
        (0, 10, 0, 20),
        (0, 10, 10, 0),
        (0, 10, 10, 20),
    ],
}

# Clean up '0' top/bottom flats so they don't collapse into dots (use direct 45° corners!).
GLYPHS["0"] = [
    (0, 4.4, 4.4, 0),
    (5.6, 0, 10, 4.4),
    (10, 4.4, 10, 15.6),
    (10, 15.6, 5.6, 20),
    (4.4, 20, 0, 15.6),
    (0, 15.6, 0, 4.4),
    (2.1, 14.0, 7.9, 6.0),
]

WORD = "XEN0LINK"
SCALE = 8.0
GLYPH_W = {
    "I": 8.4,
}
GLYPH_GAP = 4.6
PAD_X = 96.0
PAD_Y = 74.0

total_units = sum(GLYPH_W.get(ch, 10.0) for ch in WORD) + GLYPH_GAP * (len(WORD) - 1)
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
    cursor += GLYPH_W.get(ch, 10.0) + GLYPH_GAP

# Cohesive Yautja angular framing brackets + broken top/bottom telemetry rails
wm_accents = [
    (34, PAD_Y - 10, 56, PAD_Y - 32),
    (34, PAD_Y - 10, 34, PAD_Y + 46),
    (34, wm_h - PAD_Y + 10, 56, wm_h - PAD_Y + 32),
    (34, wm_h - PAD_Y + 10, 34, wm_h - PAD_Y - 46),
    (wm_w - 34, PAD_Y - 10, wm_w - 56, PAD_Y - 32),
    (wm_w - 34, PAD_Y - 10, wm_w - 34, PAD_Y + 46),
    (wm_w - 34, wm_h - PAD_Y + 10, wm_w - 56, wm_h - PAD_Y + 32),
    (wm_w - 34, wm_h - PAD_Y + 10, wm_w - 34, wm_h - PAD_Y - 46),
    (PAD_X, 26, wm_w * 0.36, 26),
    (wm_w * 0.64, 26, wm_w - PAD_X, 26),
    (PAD_X, wm_h - 26, wm_w * 0.36, wm_h - 26),
    (wm_w * 0.64, wm_h - 26, wm_w - PAD_X, wm_h - 26),
]

wm_img = render_alien_segments(
    (wm_w, wm_h),
    wm_segments,
    stroke=10.5,
    gap=6.4,
    glow_radius=10,
    accent_segments=wm_accents,
    accent_stroke=3.2,
    bg=True,
    ss=2,
)
wm_img.save(assets / "wordmark.png")
write_svg(
    assets / "wordmark.svg",
    wm_w,
    wm_h,
    wm_segments,
    stroke=10.5,
    gap=6.4,
    accent_segments=wm_accents,
    accent_stroke=3.2,
)
print(
    f"Generated refined Yautja-inspired mark.png, mark.svg, xenolink.ico, wordmark.png ({wm_w}x{wm_h}), wordmark.svg"
)
