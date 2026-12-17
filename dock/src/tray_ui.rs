//! The apps running in the background (the notification area's icons), 2026-12-17: the chevron stretches the dock itself
//! upward (the Start panel's stretch, as the pendências do) to a horizontal row of their icons, just the icons (the user:
//! no text on them); the app's name shows above the icon the cursor rests on. A left click is the app's own click, a
//! right click its own menu, on the whole tile (16 px icons used to be the only target).
use super::*;

const TILE: f32 = 40.0;
const ICON: f32 = 22.0;
const GAP: f32 = 4.0;
const SIDE: f32 = 12.0;
const PAD: f32 = 10.0;

/// a tooltip's first line is the app's name ("Discord - 3 menções" → "Discord")
pub(super) fn tip_name(tip: &str, id: &str) -> String {
    let first = tip.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned);
    first.unwrap_or_else(|| id.rsplit(['\\', '/']).next().unwrap_or(id).trim_end_matches(".exe").to_owned())
}

impl Dock {
    /// The icons into `vis`; returns the grown part's size (the dock's width, wider if the row needs it).
    pub(super) fn tray_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<((f32, f32, f32, f32), PanelHit, Option<SpriteVisual>)>) -> Result<(f32, f32)> {
        let (s, c) = (self.s, self.c.clone());
        let icons = self.tray_icons.clone();
        let n = icons.len().max(1);
        let (tile, gap, side) = (TILE * s, GAP * s, SIDE * s);
        // one row while it fits the dock's width, then more rows
        let fit = (((self.lay.pill_w - 2.0 * side + gap) / (tile + gap)).floor() as usize).max(1);
        let cols = n.min(fit);
        let rows = n.div_ceil(cols);
        let row_w = cols as f32 * tile + (cols - 1) as f32 * gap;
        let w = self.lay.pill_w.max(row_w + 2.0 * side);
        let h = PAD * s + rows as f32 * tile + (rows - 1) as f32 * gap + 2.0 * s;
        // packed to the right: the chevron that opened it is at the dock's right end
        let ox = w - side - row_w;
        for (i, icon) in icons.iter().enumerate() {
            let (row, col) = (i / cols, i % cols);
            let (x, y) = (ox + col as f32 * (tile + gap), PAD * s + row as f32 * (tile + gap));
            let hover = c.CreateSpriteVisual()?;
            solid(&c, &hover, Rgba(255, 255, 255, 0.12), tile, tile, 12.0 * s)?;
            hover.SetOffset(v3(x, y))?;
            hover.SetOpacity(0.0)?;
            vis.Children()?.InsertAtTop(&hover)?;
            // its brush cached until the icon's pixels change
            let hash = icon.px.len() ^ icon.px.iter().step_by(97).fold(0usize, |h, &b| h.wrapping_mul(31).wrapping_add(b as usize));
            let brush = match self.tray_brushes.get(&icon.id) {
                Some((hh, b)) if *hh == hash => Some(b.clone()),
                _ => self.gfx.pixels_brush(&c, &icon.px, icon.w, icon.h).ok(),
            };
            if let Some(b) = brush {
                self.tray_brushes.insert(icon.id.clone(), (hash, b.clone()));
                let is = ICON * s;
                let sp = c.CreateSpriteVisual()?;
                sp.SetBrush(&b)?;
                sp.SetSize(v2(is, is))?;
                sp.SetOffset(v3(x + (tile - is) / 2.0, y + (tile - is) / 2.0))?;
                vis.Children()?.InsertAtTop(&sp)?;
            }
            hits.push(((x, y, tile, tile), PanelHit::Icon(icon.id.clone()), Some(hover)));
        }
        self.tray_brushes.retain(|id, _| icons.iter().any(|i| &i.id == id));
        Ok((w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_name_is_the_tooltips_first_line() {
        assert_eq!(tip_name("Discord\n3 menções", "x"), "Discord");
        assert_eq!(tip_name("", r"C:\Apps\nvcontainer.exe"), "nvcontainer");
    }
}
