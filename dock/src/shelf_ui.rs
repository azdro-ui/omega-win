//! The shelf in the dock (2026-12-22): files dropped on it wait there until they are dragged out, together or one by
//! one, copied, shared, zipped or converted (shelf.rs does the work). It opens as a glass panel over its icon.
use super::*;
use crate::shelf::{self, Entry, Img, News};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;

const W: f32 = 320.0;
const ROW: f32 = 38.0;
const HEAD: f32 = 58.0;
const SHOWN: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ShelfHit { All, File(usize), Out(usize), Zip, Images, Copy, Share, Clear }

#[derive(Default)]
pub(super) struct Shelf {
    pub(super) files: Vec<Entry>,
    /// what is being done to them; nothing else starts meanwhile
    pub(super) busy: Option<&'static str>,
    from: usize,
    /// pressed on a file (or on all of them), and where: moving from there drags it out
    press: Option<(ShelfHit, f32, f32)>,
    share: Option<(DataTransferManager, EventRegistrationToken)>,
}

fn many(n: usize) -> String { if n == 1 { "1 arquivo".into() } else { format!("{n} arquivos") } }
fn weight(b: u64) -> String {
    match b { 0..1024 => format!("{b} B"), 1024..1_048_576 => format!("{} KB", b >> 10), 1_048_576..1_073_741_824 => format!("{:.1} MB", b as f64 / 1_048_576.0), _ => format!("{:.1} GB", b as f64 / 1_073_741_824.0) }.replace('.', ",")
}
/// Files made take the place of what they were made from (which stays on disk, only leaves the shelf).
fn replace(files: &mut Vec<Entry>, made: &[(Vec<String>, String)]) {
    for (from, to) in made {
        let at = files.iter().position(|e| from.contains(&e.path)).unwrap_or(files.len());
        files.retain(|e| !from.contains(&e.path));
        files.insert(at.min(files.len()), Entry { path: to.clone(), dir: false, size: 0 });
    }
}

impl Dock {
    pub fn shelf_load(&mut self) { let v = shelf::load(); if !v.is_empty() { shelf::look(v); } }
    fn shelf_paths(&self) -> Vec<String> { self.shelf.files.iter().map(|e| e.path.clone()).collect() }
    pub(super) fn shelf_tip(&self) -> String {
        match (self.shelf.busy, self.shelf.files.len()) {
            (Some(b), _) => format!("Prateleira · {b}"),
            (_, 0) => "Prateleira · arraste arquivos até aqui".into(),
            (_, n) => format!("Prateleira · {}", many(n)),
        }
    }

    pub(super) fn shelf_panel(&mut self) {
        self.shelf.from = 0;
        if !self.panel_is(PanelKind::Shelf) { self.shelf_look(); }
        self.toggle_panel(PanelKind::Shelf);
        self.sync_reveal();
    }
    fn shelf_look(&mut self) {
        for e in self.shelf.files.clone() { if !self.app_icons.contains_key(&format!("@file:{}", e.path)) { self.send(&format!("fileicon {}", e.path)); } }
        if !self.shelf.files.is_empty() { shelf::look(self.shelf_paths()); }
    }
    fn shelf_changed(&mut self) {
        shelf::save(&self.shelf.files);
        self.shelf.from = self.shelf.from.min(self.shelf.files.len().saturating_sub(SHOWN));
        self.shelf_draw();
    }
    fn shelf_draw(&mut self) {
        self.refresh();
        if self.panel_is(PanelKind::Shelf) { self.panel_rebuild(PanelKind::Shelf); }
    }

    pub(super) fn shelf_add(&mut self, paths: Vec<String>) {
        for p in paths { if !self.shelf.files.iter().any(|e| e.path.eq_ignore_ascii_case(&p)) { self.shelf.files.push(Entry { path: p, dir: false, size: 0 }); } }
        self.shelf_changed();
        self.shelf_look(); // sizes, folders, icons
    }

    pub(super) fn shelf_news(&mut self, n: News) {
        match n {
            News::Here { asked, found } => {
                let old = self.shelf.files.clone();
                for e in &found { match self.shelf.files.iter_mut().find(|f| f.path == e.path) { Some(f) => *f = e.clone(), None if old.is_empty() => self.shelf.files.push(e.clone()), None => {} } }
                self.shelf.files.retain(|f| !asked.contains(&f.path) || found.iter().any(|e| e.path == f.path)); // gone from the disk
                if self.shelf.files != old { self.shelf_changed(); }
            }
            News::Done { made, failed } => {
                self.shelf.busy = None;
                replace(&mut self.shelf.files, &made);
                self.shelf_changed();
                self.shelf_look();
                if let Some(i) = self.items.iter().position(|it| it.kind == Kind::Shelf) { self.bounce(i); }
                if failed > 0 { self.send(&format!("toast Prateleira\tNão deu certo com {}. Os originais continuam como estavam.", many(failed))); }
                else if made.is_empty() { self.send(&format!("toast Prateleira\tNada a fazer: as imagens já têm até {} px.", shelf::SMALL)); }
                else if !self.panel_is(PanelKind::Shelf) { self.send(&format!("toast Prateleira\tPronto: {}", made.iter().map(|m| Entry { path: m.1.clone(), dir: false, size: 0 }.name()).take(3).collect::<Vec<_>>().join(", "))); }
            }
            News::Share(items) => { self.shelf.busy = None; self.shelf_draw(); if let Err(e) = self.shelf_share(items) { log(&format!("share: {e}")); self.shelf_no_share(); } }
            News::NoShare => { self.shelf.busy = None; self.shelf_draw(); self.shelf_no_share(); }
        }
    }
    fn shelf_no_share(&mut self) { self.send("toast Prateleira\tO Windows não abriu a janela de envio. Use Copiar e cole onde quiser."); }

    /// Windows' own share window, over the dock.
    fn shelf_share(&mut self, items: shelf::Items) -> Result<()> {
        let win: IDataTransferManagerInterop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        if let Some((m, t)) = self.shelf.share.take() { let _ = m.RemoveDataRequested(t); }
        unsafe {
            let m: DataTransferManager = win.GetForWindow(self.hwnd)?;
            let title = HSTRING::from(many(items.0.len()));
            let t = m.DataRequested(&TypedEventHandler::new(move |_, a: &Option<DataRequestedEventArgs>| {
                let Some(a) = a else { return Ok(()) };
                let all: &shelf::Items = &items; // captured whole: its field alone is not Send
                let d = a.Request()?.Data()?;
                d.Properties()?.SetTitle(&title)?;
                let list: windows::Foundation::Collections::IIterable<windows::Storage::IStorageItem> = all.0.iter().cloned().map(Some).collect::<Vec<_>>().try_into()?;
                d.SetStorageItemsReadOnly(&list)
            }))?;
            self.shelf.share = Some((m, t));
            self.close_panel();
            crate::agent_win::focus(self.hwnd); // it opens only for the window in front
            win.ShowShareUIForWindow(self.hwnd)
        }
    }

    // ---------- the panel ----------

    pub(super) fn shelf_build(&mut self, vis: &ContainerVisual, hits: &mut Vec<PanelHits>) -> Result<(f32, f32)> {
        let (s, c) = (self.s, self.c.clone());
        let add = ajustes::Put(vis);
        let n = self.shelf.files.len();
        let from = self.shelf.from;
        let text = |me: &Self, t: &str, size: f32, bold: bool, color: Rgba, x: f32, y: f32, w: f32, align: i8| -> Result<()> {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&me.gfx.text_brush(&c, (w * s) as u32, (20.0 * s) as u32, s, align, &[Line { text: t, size, bold, color, top: 1.0 }])?)?;
            v.SetSize(v2(w * s, 20.0 * s))?;
            add.at(&v, x * s, y * s)
        };
        let light = |x: f32, y: f32, w: f32, h: f32, r: f32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            solid(&c, &v, HOVER, w * s, h * s, r * s)?;
            v.SetOpacity(0.0)?;
            add.at(&v, x * s, y * s)?;
            Ok(v)
        };
        let area = |x: f32, y: f32, w: f32, h: f32| (x * s, y * s, w * s, h * s);
        let pic = |b: Option<CompositionBrush>, x: f32, y: f32, d: f32| -> Result<()> {
            let Some(b) = b else { return Ok(()) };
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&b)?;
            v.SetSize(v2(d * s, d * s))?;
            add.at(&v, x * s, y * s)
        };
        if n == 0 {
            pic(self.svg("shelf", 26.0, TEXT2), W / 2.0 - 13.0, 18.0, 26.0)?;
            text(self, "Arraste arquivos até o ícone da prateleira", 13.0, true, TEXT, 10.0, 52.0, W - 20.0, 0)?;
            text(self, "Eles esperam aqui; os originais não saem do lugar.", 11.5, false, TEXT2, 10.0, 72.0, W - 20.0, 0)?;
            return Ok((W * s, 104.0 * s));
        }

        // all of them: the handle to drag them out together
        let glow = light(6.0, 6.0, W - 12.0, HEAD - 8.0, 18.0)?;
        if self.shelf.busy.is_none() { hits.push((area(6.0, 6.0, W - 12.0, HEAD - 8.0), PanelHit::Shelf(ShelfHit::All), Some(glow))); }
        pic(self.svg("shelf-full", 24.0, TEXT), 18.0, 19.0, 24.0)?;
        let total: u64 = self.shelf.files.iter().map(|e| if e.dir { 0 } else { e.size }).sum();
        text(self, &if total > 0 { format!("{} · {}", many(n), weight(total)) } else { many(n) }, 14.0, true, TEXT, 56.0, 12.0, W - 72.0, -1)?;
        let sub = match self.shelf.busy {
            Some(b) => format!("{b}…"),
            None if n > SHOWN => format!("{} a {} de {n} · role para ver mais", from + 1, (from + SHOWN).min(n)),
            None => "Arraste daqui para levar todos".into(),
        };
        text(self, &sub, 11.5, false, TEXT2, 56.0, 31.0, W - 72.0, -1)?;

        let mut y = HEAD;
        for i in from..(from + SHOWN).min(n) {
            let e = self.shelf.files[i].clone();
            let row = light(8.0, y, W - 16.0, ROW, 12.0)?;
            let icon = match self.app_icons.get(&format!("@file:{}", e.path)) { Some(b) => b.cast().ok(), None => self.svg(if e.dir { "folder" } else { "note" }, 22.0, TEXT2) };
            pic(icon, 18.0, y + 8.0, 22.0)?;
            text(self, &e.name(), 13.0, false, TEXT, 56.0, y + 9.0, W - 56.0 - 116.0, -1)?;
            if !e.dir && e.size > 0 { text(self, &weight(e.size), 11.0, false, gfx::TEXT3, W - 112.0, y + 10.0, 66.0, 1)?; }
            let x = light(W - 40.0, y + 5.0, 28.0, 28.0, 14.0)?;
            pic(self.svg("close", 12.0, TEXT2), W - 32.0, y + 13.0, 12.0)?;
            if self.shelf.busy.is_none() {
                hits.push((area(W - 40.0, y + 5.0, 28.0, 28.0), PanelHit::Shelf(ShelfHit::Out(i)), Some(x)));
                hits.push((area(8.0, y, W - 16.0, ROW), PanelHit::Shelf(ShelfHit::File(i)), Some(row)));
            }
            y += ROW;
        }
        y += 6.0;

        let mut acts = vec![("zip", "Compactar", ShelfHit::Zip)];
        if self.shelf.files.iter().any(Entry::image) { acts.push(("image", "Imagens", ShelfHit::Images)); }
        acts.extend([("copy", "Copiar", ShelfHit::Copy), ("share", "Enviar", ShelfHit::Share), ("close", "Limpar", ShelfHit::Clear)]);
        let bw = (W - 16.0) / acts.len() as f32;
        for (k, (icon, name, hit)) in acts.into_iter().enumerate() {
            let x = 8.0 + k as f32 * bw;
            let hover = light(x, y, bw, 50.0, 14.0)?;
            let ink = if self.shelf.busy.is_some() { Rgba(255, 255, 255, 0.25) } else { TEXT };
            pic(self.svg(icon, 18.0, ink), x + bw / 2.0 - 9.0, y + 8.0, 18.0)?;
            text(self, name, 11.0, false, if self.shelf.busy.is_some() { ink } else { TEXT2 }, x, y + 28.0, bw, 0)?;
            if self.shelf.busy.is_none() { hits.push((area(x, y, bw, 50.0), PanelHit::Shelf(hit), Some(hover))); }
        }
        Ok((W * s, (y + 58.0) * s))
    }

    pub(super) fn shelf_wheel(&mut self, up: bool) {
        let max = self.shelf.files.len().saturating_sub(SHOWN);
        let to = if up { self.shelf.from.saturating_sub(1) } else { (self.shelf.from + 1).min(max) };
        if to != self.shelf.from { self.shelf.from = to; self.panel_rebuild(PanelKind::Shelf); }
    }

    fn shelf_convert(&mut self, to: Img) {
        if self.shelf.busy.is_some() { return; }
        let v: Vec<String> = self.shelf.files.iter().filter(|e| e.image()).map(|e| e.path.clone()).collect();
        if v.is_empty() { return; }
        self.shelf.busy = Some(if to == Img::Small { "reduzindo as imagens" } else { "convertendo as imagens" });
        shelf::images(v, to);
        self.shelf_draw();
    }

    pub(super) fn shelf_click(&mut self, hit: ShelfHit, click: Click) {
        if self.shelf.busy.is_some() { return; }
        if let (ShelfHit::File(i), Click::Right) = (hit, click) {
            let Some(p) = self.shelf.files.get(i).map(|e| e.path.clone()) else { return };
            let (open, show, out) = (p.clone(), p.clone(), p);
            self.menu_show(Some(&Kind::Shelf), vec![
                row("window", "Abrir", move |d| d.send(&format!("shellopen {open}"))),
                row("folder", "Mostrar na pasta", move |d| d.send(&format!("showfile {show}"))),
                None,
                row("close", "Tirar da prateleira", move |d| { d.shelf.files.retain(|e| e.path != out); d.shelf_changed(); }),
            ]);
            return;
        }
        if !matches!(click, Click::Left) { return; }
        match hit {
            ShelfHit::All => {}
            ShelfHit::File(i) => { if let Some(e) = self.shelf.files.get(i) { self.send(&format!("shellopen {}", e.path)); self.close_panel(); } }
            ShelfHit::Out(i) => { if i < self.shelf.files.len() { self.shelf.files.remove(i); self.shelf_changed(); } }
            ShelfHit::Zip => { self.shelf.busy = Some("compactando"); shelf::zip(self.shelf_paths()); self.shelf_draw(); }
            ShelfHit::Images => self.menu_show(Some(&Kind::Shelf), vec![
                row("image", "Converter em JPG", |d| d.shelf_convert(Img::Jpg)),
                row("image", "Converter em PNG", |d| d.shelf_convert(Img::Png)),
                row("less", format!("Reduzir para {} px", shelf::SMALL), |d| d.shelf_convert(Img::Small)),
            ]),
            ShelfHit::Copy => {
                let ok = shelf::copy(&self.shelf_paths());
                self.send(if ok { "toast Prateleira\tCopiado. Cole com Ctrl+V numa pasta, conversa ou e-mail." } else { "toast Prateleira\tNão consegui copiar. Tente de novo." });
                self.close_panel();
            }
            ShelfHit::Share => { self.shelf.busy = Some("preparando o envio"); shelf::share(self.shelf_paths()); self.shelf_draw(); }
            ShelfHit::Clear => { self.shelf.files.clear(); self.shelf_changed(); }
        }
    }

    // ---------- dragging out ----------

    pub(super) fn shelf_down(&mut self, hit: ShelfHit, x: f32, y: f32) {
        if !matches!(hit, ShelfHit::All | ShelfHit::File(_)) { return; }
        self.shelf.press = Some((hit, x, y));
        unsafe { SetCapture(self.hwnd); }
    }
    /// Let go (or taken away) without dragging: true when it had been pressed.
    pub(super) fn shelf_up(&mut self) -> bool { self.shelf.press.take().is_some() }
    /// The mouse moved with a file pressed: far enough, it is dragged out. The drag runs its own message loop, so it
    /// starts from the window procedure (WM_SHELF_DRAG), with nothing of the dock borrowed.
    pub(super) fn shelf_move(&mut self, x: f32, y: f32) -> bool {
        let Some((_, x0, y0)) = self.shelf.press else { return false };
        if (x - x0).hypot(y - y0) >= 6.0 * self.s { unsafe { let _ = PostMessageW(self.hwnd, WM_SHELF_DRAG, WPARAM(0), LPARAM(0)); } }
        true
    }
    /// What to drag; the panel gets out of the way.
    pub fn shelf_drag(&mut self) -> Vec<String> {
        let v = match self.shelf.press.take() {
            Some((ShelfHit::All, ..)) => self.shelf_paths(),
            Some((ShelfHit::File(i), ..)) => self.shelf.files.get(i).map(|e| vec![e.path.clone()]).unwrap_or_default(),
            _ => return vec![],
        };
        unsafe {
            let _ = ReleaseCapture();
            // already let go: a drag starting now would drop them right there
            if GetKeyState(1) >= 0 && GetKeyState(2) >= 0 { return vec![]; }
        }
        self.mouse_leave();
        v
    }
    /// Dropped: a file that was moved away leaves the shelf.
    pub fn shelf_dropped(&mut self) { shelf::look(self.shelf_paths()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn made_files_take_the_originals_place() {
        let e = |p: &str| Entry { path: p.into(), dir: false, size: 0 };
        let mut v = vec![e("a.txt"), e("b.png"), e("c.png")];
        replace(&mut v, &[(vec!["b.png".into()], "b.jpg".into())]);
        assert_eq!(v, [e("a.txt"), e("b.jpg"), e("c.png")]);
        replace(&mut v, &[(vec!["a.txt".into(), "b.jpg".into(), "c.png".into()], "z.zip".into())]);
        assert_eq!(v, [e("z.zip")]);
        assert_eq!([weight(900), weight(2048), weight(1_572_864), weight(3 << 30)], ["900 B", "2 KB", "1,5 MB", "3,0 GB"]);
    }
}
