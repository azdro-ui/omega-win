"""Builds the three Omega logo concepts as clean SVG (black on white, 256 canvas); geometry computed, not drawn by hand."""
import math, os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
F = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")

def svg(body, w=256, h=256):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{body}</svg>\n'

def arch(cx, cy, R, r, gap):
    """an annulus open at the bottom by a vertical slot of half-width `gap` (the Ω's arch)"""
    yo, yi = cy + math.sqrt(R * R - gap * gap), cy + math.sqrt(r * r - gap * gap)
    return (f"M{F(cx+gap)} {F(yo)}A{R} {R} 0 1 0 {F(cx-gap)} {F(yo)}"
            f"L{F(cx-gap)} {F(yi)}A{r} {r} 0 1 1 {F(cx+gap)} {F(yi)}Z")

def pill(x, y, w, h):
    r = h / 2
    return f"M{F(x+r)} {F(y)}H{F(x+w-r)}A{F(r)} {F(r)} 0 0 1 {F(x+w-r)} {F(y+h)}H{F(x+r)}A{F(r)} {F(r)} 0 0 1 {F(x+r)} {F(y)}Z"

def circle(cx, cy, r):
    return f"M{F(cx-r)} {F(cy)}a{F(r)} {F(r)} 0 1 0 {F(2*r)} 0a{F(r)} {F(r)} 0 1 0 {F(-2*r)} 0Z"

# A — the Ω standing on the dock: the arch's feet are one pill (the dock), slightly wider than the arch
a = [arch(128, 116, 86, 52, 38), pill(30, 184, 196, 34)]  # separate shapes: overlaps must add, not cancel
# B — the pixel Ω: 8 x 8 cells of 28 (the dock's pixel-art animations), centred
rows = ["..####..", ".######.", "##....##", "##....##", "##....##", ".##..##.", "..#..#..", "###..###"]
c, o = 28, 16
b = ["".join(f"M{o+x*c} {o+y*c}h{c}v{c}h-{c}Z" for y, r in enumerate(rows) for x, ch in enumerate(r) if ch == "#")]
# C — Omeguinha: a fuller Ω with two round eyes cut out of its crown, two feet
cc = [arch(128, 112, 90, 50, 36) + circle(106, 50, 11) + circle(150, 50, 11), pill(26, 182, 90, 36), pill(140, 182, 90, 36)]

for name, d, rule in [("a", a, "nonzero"), ("b", b, "nonzero"), ("c", cc, "evenodd")]:
    paths = "".join(f'<path fill="#141413" fill-rule="{rule}" d="{x}"/>' for x in d)
    open(f"concept-{name}.svg", "w").write(svg(paths))
    # lockups for the concept sheet: the mark + the name (exploration only: live <text>, to be drawn as paths in the kit)
    open(f"concept-{name}-lockup.svg", "w").write(svg(
        f'<g transform="translate(0 40) scale(.6875)">{paths}</g>'
        f'<text x="212" y="168" font-family="Georgia, serif" font-size="96" fill="#141413" letter-spacing="-2">Omega</text>', 560, 256))
print("ok")
