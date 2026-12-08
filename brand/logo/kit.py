"""The Omega logo kit (direction B, the pixel Ω): masters built on the same pixel grid, no fonts, no live text.
Outputs in final/: omega-symbol.svg (256, cell 28), omega-symbol-small.svg (8x8 exact grid: 16/32/48 px stay crisp),
omega-horizontal.svg and omega-stacked.svg (Ω + OMEGA in pixel letters), plus the on-dark and on-tile artwork for the board."""
import os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
os.makedirs("final", exist_ok=True)

BLUE, INK, IVORY, WHITE = "#3884FC", "#141413", "#FAF9F5", "#FFFFFF"
OMEGA = ["..####..", ".######.", "##....##", "##....##", "##....##", ".##..##.", "..#..#..", "###..###"]
# the wordmark: 5 x 7 pixel capitals drawn for this logo (same cell as the Ω)
GLYPHS = {
    "O": [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
    "M": ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
    "E": ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
    "G": [".####", "#....", "#....", "#.###", "#...#", "#...#", ".###."],
    "A": [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
}

def cells(rows, x0, y0, c):
    """one path of merged horizontal runs (fewer nodes than one square per cell)"""
    d = []
    for y, r in enumerate(rows):
        x = 0
        while x < len(r):
            if r[x] == "#":
                s = x
                while x < len(r) and r[x] == "#": x += 1
                d.append(f"M{x0 + s * c} {y0 + y * c}h{(x - s) * c}v{c}h-{(x - s) * c}Z")
            else:
                x += 1
    return "".join(d)

def word(x0, y0, c):
    d, x = [], x0
    for ch in "OMEGA":
        d.append(cells(GLYPHS[ch], x, y0, c)); x += 6 * c
    return "".join(d)

def svg(w, h, body, extra=""):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"{extra}>{body}</svg>\n'

C = 28
def write(name, text): open(os.path.join("final", name), "w").write(text)

# symbol: 8 cells of 28 = 224, centred in 256
write("omega-symbol.svg", svg(256, 256, f'<path fill="{BLUE}" d="{cells(OMEGA, 16, 16, C)}"/>'))
# small-size cut: the exact 8 x 8 grid (at 16 px every cell is 2 x 2 device pixels)
write("omega-symbol-small.svg", svg(8, 8, f'<path fill="{BLUE}" d="{cells(OMEGA, 0, 0, 1)}"/>', ' shape-rendering="crispEdges"'))

def horizontal(mark, text):
    # Ω 8 cells tall, the word 7 cells tall sitting on the Ω's baseline, 3 cells apart; 16 margin
    w = 16 * 2 + (8 + 3 + 29) * C
    return svg(w, 256, f'<path fill="{mark}" d="{cells(OMEGA, 16, 16, C)}"/><path fill="{text}" d="{word(16 + 11 * C, 16 + C, C)}"/>')
def stacked(mark, text):
    w, h = 16 * 2 + 29 * C, 16 * 2 + (8 + 2 + 7) * C
    return svg(w, h, f'<path fill="{mark}" d="{cells(OMEGA, 16 + (29 - 8) * C // 2, 16, C)}"/><path fill="{text}" d="{word(16, 16 + 10 * C, C)}"/>')

write("omega-horizontal.svg", horizontal(BLUE, INK))
write("omega-stacked.svg", stacked(BLUE, INK))
write("omega-horizontal-on-dark.svg", horizontal(BLUE, WHITE))
# the app icon: white Ω on the blue tile (the tile radius of Windows 11 icons, ~22 % of the side)
write("omega-app-tile.svg", svg(256, 256, f'<rect width="256" height="256" rx="56" fill="{BLUE}"/><path fill="{WHITE}" d="{cells(OMEGA, 48, 48, 20)}"/>'))
print("ok")
