//! The shelf's work on files (2026-12-22): what is on it, zipping, converting images, handing the files to another
//! program (drag, copy, share). It holds only paths: an original is never moved, changed or deleted, and a new file
//! never takes an existing one's name. Everything slow runs on its own thread and answers with Msg::Shelf.
use crate::agent::{say, spawn, Msg};
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Storage::{IStorageItem, StorageFile, StorageFolder};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub path: String, pub dir: bool, pub size: u64 }
impl Entry {
    pub fn name(&self) -> String { Path::new(&self.path).file_name().map_or_else(|| self.path.clone(), |n| n.to_string_lossy().into_owned()) }
    pub fn image(&self) -> bool { !self.dir && ["jpg", "jpeg", "png", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff"].contains(&ext(&self.path).as_str()) }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Img { Jpg, Png, Small }
pub const SMALL: u32 = 1920;

/// WinRT storage items are agile: any thread may use them.
#[derive(Debug, PartialEq)]
pub struct Items(pub Vec<IStorageItem>);
unsafe impl Send for Items {}

#[derive(Debug, PartialEq)]
pub enum News {
    /// which of the files looked at are still there
    Here { asked: Vec<String>, found: Vec<Entry> },
    /// each file made and what it was made from; how many failed
    Done { made: Vec<(Vec<String>, String)>, failed: usize },
    Share(Items),
    NoShare,
}

fn ext(p: &str) -> String { Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
fn home() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()) }
fn file() -> PathBuf { home().join(r".omega\shelf.json") }
pub fn load() -> Vec<String> { std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
pub fn save(v: &[Entry]) {
    let paths: Vec<&str> = v.iter().map(|e| e.path.as_str()).collect();
    let _ = std::fs::write(file(), serde_json::to_string(&paths).unwrap_or_default());
}

/// Which are still there (off the UI thread: a sleeping disk or a network folder can take seconds).
pub fn look(asked: Vec<String>) {
    spawn("shelf-look", move || {
        let found = asked.iter().filter_map(|p| std::fs::metadata(p).ok().map(|m| Entry { path: p.clone(), dir: m.is_dir(), size: m.len() })).collect();
        say(Msg::Shelf(News::Here { asked, found }));
    });
}

// ---------- new files ----------

/// A new empty file `stem.ext` in `dir`, or `stem (2).ext`...: creating it is what reserves the name.
fn create(dir: &Path, stem: &str, ext: &str) -> io::Result<(PathBuf, std::fs::File)> {
    for n in 1..1000 {
        let p = dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return Ok((p, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
/// Beside the original, or in Downloads where that folder can't be written (a CD, a protected folder).
fn beside(of: &Path, stem: &str, ext: &str) -> io::Result<(PathBuf, std::fs::File)> {
    of.parent().map_or(Err(io::ErrorKind::NotFound.into()), |d| create(d, stem, ext)).or_else(|_| create(&home().join("Downloads"), stem, ext))
}

/// `name`, or `name (2)`... when the zip already has one: files from different folders can share a name.
fn once(name: &str, used: &mut HashSet<String>) -> String {
    let p = Path::new(name);
    let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (1..).map(|n| if n == 1 { name.to_owned() } else { format!("{stem} ({n}){ext}") }).find(|n| used.insert(n.to_lowercase())).unwrap_or_default()
}

type Zip = zip::ZipWriter<io::BufWriter<std::fs::File>>;
fn options(m: &std::fs::Metadata, name: &str) -> zip::write::SimpleFileOptions {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::{Storage::FileSystem::FileTimeToLocalFileTime, System::WindowsProgramming::FileTimeToDosDateTime};
    // already compressed: stored, much faster and no bigger
    let packed = ["jpg", "jpeg", "png", "webp", "heic", "heif", "avif", "gif", "mp4", "mov", "mkv", "avi", "webm", "mp3", "m4a", "aac", "ogg", "flac", "zip", "rar", "7z", "gz", "docx", "xlsx", "pptx"].contains(&ext(name).as_str());
    let mut o = zip::write::SimpleFileOptions::default().large_file(m.len() >= u32::MAX as u64)
        .compression_method(if packed { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated });
    let t = m.last_write_time();
    let (utc, mut local, mut date, mut time) = (FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }, FILETIME::default(), 0u16, 0u16);
    if unsafe { FileTimeToLocalFileTime(&utc, &mut local).and_then(|_| FileTimeToDosDateTime(&local, &mut date, &mut time)) }.is_ok() {
        if let Ok(d) = zip::DateTime::try_from_msdos(date, time) { o = o.last_modified_time(d); }
    }
    o
}
fn add(z: &mut Zip, p: &Path, name: &str, out: &Path) -> io::Result<()> {
    if p == out { return Ok(()); } // the zip being written, inside a folder that goes into it
    let m = std::fs::metadata(p)?;
    if m.is_dir() {
        z.add_directory(name, options(&m, ""))?;
        for e in std::fs::read_dir(p)? {
            let e = e?;
            if e.file_type()?.is_symlink() { continue; } // a link or junction can lead back up here: not followed
            add(z, &e.path(), &format!("{name}/{}", e.file_name().to_string_lossy()), out)?;
        }
        return Ok(());
    }
    z.start_file(name, options(&m, name))?;
    io::copy(&mut std::fs::File::open(p)?, z).map(|_| ())
}
/// All or nothing: a file that can't be read fails the whole zip, never one silently short of it.
fn zip_all(paths: &[String]) -> io::Result<PathBuf> {
    let first = Path::new(paths.first().ok_or(io::ErrorKind::NotFound)?);
    let stem = if paths.len() > 1 { "Arquivos".into() } else { if first.is_dir() { first.file_name() } else { first.file_stem() }.unwrap_or_default().to_string_lossy().into_owned() };
    let (out, f) = beside(first, if stem.is_empty() { "Arquivos" } else { &stem }, "zip")?;
    let run = || -> io::Result<()> {
        let (mut z, mut used) = (zip::ZipWriter::new(io::BufWriter::new(f)), HashSet::new());
        for p in paths {
            let p = Path::new(p);
            add(&mut z, p, &once(&p.file_name().map_or("Disco".into(), |n| n.to_string_lossy()), &mut used), &out)?;
        }
        z.finish()?.flush()
    };
    let r = run();
    if let Err(e) = r { let _ = std::fs::remove_file(&out); return Err(e); }
    Ok(out)
}
pub fn zip(paths: Vec<String>) {
    spawn("shelf-zip", move || {
        let r = zip_all(&paths).map_err(|e| crate::log(&format!("shelf zip: {e}")));
        say(Msg::Shelf(match r {
            Ok(p) => News::Done { made: vec![(paths, p.to_string_lossy().into_owned())], failed: 0 },
            Err(_) => News::Done { made: vec![], failed: 1 },
        }));
    });
}

// ---------- images (WIC: whatever Windows itself can open) ----------

/// EXIF orientation -> what turns the picture upright. Lost with the metadata, a phone's photo would come out lying down.
fn upright(o: u16) -> WICBitmapTransformOptions {
    match o {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}
/// `w` x `h` with its longer side at `max`; None when it already fits
fn shrink(w: u32, h: u32, max: u32) -> Option<(u32, u32)> {
    let long = w.max(h);
    (long > max).then(|| { let k = max as f64 / long as f64; (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1)) })
}
/// premultiplied BGRA -> BGR over white, rows padded to 4 bytes
fn flatten(px: &[u8], w: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() / 4 * 3 + 4 * (px.len() / (w * 4)));
    for row in px.chunks_exact(w * 4) {
        for p in row.chunks_exact(4) { for c in &p[..3] { out.push(c.saturating_add(255 - p[3])); } }
        while out.len() % 4 != 0 { out.push(0); }
    }
    out
}

/// None: nothing to do (already small)
fn image(f: &IWICImagingFactory, src: &str, to: Img) -> std::result::Result<Option<PathBuf>, String> {
    let e = |e: Error| e.to_string();
    unsafe {
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(src), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(e)?;
        let frame = dec.GetFrame(0).map_err(e)?;
        let fmt = frame.GetPixelFormat().map_err(e)?;
        // shortcut: print (CMYK) images are refused, their colours need the profile; add IWICColorTransform if they matter
        if [GUID_WICPixelFormat32bppCMYK, GUID_WICPixelFormat64bppCMYK, GUID_WICPixelFormat40bppCMYKAlpha, GUID_WICPixelFormat80bppCMYKAlpha].contains(&fmt) { return Err("CMYK".into()); }
        let turn = frame.GetMetadataQueryReader().ok().and_then(|m| ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"].iter().find_map(|q| {
            let mut v = Default::default();
            m.GetMetadataByName(&HSTRING::from(*q), &mut v).ok()?;
            u16::try_from(&v).ok()
        })).unwrap_or(1);
        let conv = f.CreateFormatConverter().map_err(e)?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(e)?;
        let mut b: IWICBitmapSource = conv.cast().map_err(e)?;
        let (mut w, mut h) = (0, 0);
        b.GetSize(&mut w, &mut h).map_err(e)?;
        let small = if to == Img::Small { Some(shrink(w, h, SMALL)) } else { None };
        if small == Some(None) { return Ok(None); }
        if let Some(Some((nw, nh))) = small {
            let sc = f.CreateBitmapScaler().map_err(e)?;
            sc.Initialize(&b, nw, nh, WICBitmapInterpolationModeFant).map_err(e)?;
            b = sc.cast().map_err(e)?;
        }
        if upright(turn) != WICBitmapTransformRotate0 {
            let whole = f.CreateBitmapFromSource(&b, WICBitmapCacheOnLoad).map_err(e)?; // turning reads it out of order
            let r = f.CreateBitmapFlipRotator().map_err(e)?;
            r.Initialize(&whole, upright(turn)).map_err(e)?;
            b = r.cast().map_err(e)?;
        }
        b.GetSize(&mut w, &mut h).map_err(e)?;
        let len = w as u64 * h as u64 * 4;
        if len > 1 << 31 { return Err("grande demais".into()); }
        let mut px = vec![0u8; len as usize];
        b.CopyPixels(std::ptr::null(), w * 4, &mut px).map_err(e)?;
        let clear = px.chunks_exact(4).any(|p| p[3] != 255);
        let was = ext(src);
        let jpg = match to { Img::Jpg => true, Img::Png => false, Img::Small => was != "png" && !clear };
        // the colour profile goes along (a phone's P3, a camera's Adobe RGB); a grey one doesn't fit the colour image made here
        let mut n = 0;
        let grey = [GUID_WICPixelFormat8bppGray, GUID_WICPixelFormat16bppGray, GUID_WICPixelFormatBlackWhite, GUID_WICPixelFormat2bppGray, GUID_WICPixelFormat4bppGray].contains(&fmt);
        let _ = frame.GetColorContexts(&mut [], &mut n);
        let mut prof: Vec<Option<IWICColorContext>> = if grey { vec![] } else { (0..n).map(|_| f.CreateColorContext().ok()).collect() };
        if !prof.is_empty() && frame.GetColorContexts(&mut prof, &mut n).is_err() { prof.clear(); }

        let stem = Path::new(src).file_stem().unwrap_or_default().to_string_lossy().into_owned() + if to == Img::Small { " (menor)" } else { "" };
        let (out, _) = beside(Path::new(src), &stem, if jpg { "jpg" } else { "png" }).map_err(|e| e.to_string())?;
        let write = || -> Result<()> {
            let st = f.CreateStream()?;
            st.InitializeFromFilename(&HSTRING::from(out.as_path()), GENERIC_WRITE.0)?;
            let enc = f.CreateEncoder(if jpg { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng }, std::ptr::null())?;
            enc.Initialize(&st, WICBitmapEncoderNoCache)?;
            let (mut fr, mut bag) = (None, None);
            enc.CreateNewFrame(&mut fr, &mut bag)?;
            let fr: IWICBitmapFrameEncode = fr.ok_or(E_FAIL)?;
            if let (true, Some(bag)) = (jpg, &bag) {
                let mut name = HSTRING::from("ImageQuality").as_wide().iter().copied().chain([0]).collect::<Vec<u16>>();
                let opt = StructuredStorage::PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
                bag.Write(1, &opt, &VARIANT::from(0.92f32))?;
            }
            fr.Initialize(bag.as_ref())?;
            fr.SetSize(w, h)?;
            if !prof.is_empty() { let _ = fr.SetColorContexts(&prof); }
            let mut to = if jpg || !clear { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
            let want = to;
            fr.SetPixelFormat(&mut to)?;
            if to != want { return Err(E_FAIL.into()); }
            if jpg || !clear { fr.WritePixels(h, (w * 3).div_ceil(4) * 4, &flatten(&px, w as usize))?; }
            else {
                let bmp = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px)?;
                fr.WriteSource(&WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &bmp)?, std::ptr::null())?;
            }
            fr.Commit()?;
            enc.Commit()
        };
        if let Err(x) = write() { let _ = std::fs::remove_file(&out); return Err(x.to_string()); }
        Ok(Some(out))
    }
}
fn factory() -> Result<IWICImagingFactory> { unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } }
pub fn images(paths: Vec<String>, to: Img) {
    spawn("shelf-image", move || {
        crate::agent_win::com_init(false);
        let (mut made, mut failed) = (vec![], 0);
        match factory() {
            Ok(f) => for p in paths {
                match image(&f, &p, to) {
                    Ok(Some(o)) => made.push((vec![p], o.to_string_lossy().into_owned())),
                    Ok(None) => {}
                    Err(e) => { failed += 1; crate::log(&format!("shelf image {e}")); }
                }
            },
            Err(_) => failed = paths.len(),
        }
        say(Msg::Shelf(News::Done { made, failed }));
    });
}

// ---------- out to other programs ----------

/// The files as the Explorer itself would offer them.
fn data(paths: &[String]) -> Result<IDataObject> {
    unsafe {
        let mut ids: Vec<*mut Common::ITEMIDLIST> = Vec::new();
        for p in paths {
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(p.as_str()), None, &mut id, 0, None).is_ok() { ids.push(id); }
        }
        let r = if ids.is_empty() { Err(ERROR_FILE_NOT_FOUND.into()) } else {
            SHCreateShellItemArrayFromIDLists(&ids.iter().map(|p| *p as *const _).collect::<Vec<_>>()).and_then(|a| a.BindToHandler(None, &BHID_DataObject))
        };
        for id in ids { CoTaskMemFree(Some(id as _)); }
        r
    }
}
/// Drags the files out, until they are let go. What the drop does (copy, move) is the target's choice, as from the
/// Explorer; a target that asks the source to delete them is not obeyed.
pub fn drag(hwnd: HWND, paths: &[String]) {
    let r = data(paths).and_then(|d| unsafe { SHDoDragDrop(hwnd, &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) });
    if let Err(e) = r { crate::log(&format!("shelf drag: {e}")); }
}
/// Ctrl+V in a folder, a chat or an e-mail puts them there.
pub fn copy(paths: &[String]) -> bool {
    unsafe { data(paths).and_then(|d| OleSetClipboard(&d)).and_then(|_| OleFlushClipboard()).is_ok() }
}
/// Gets the files ready for Windows' share window (News::Share; the window itself opens on the UI thread).
pub fn share(paths: Vec<String>) {
    spawn("shelf-share", move || {
        crate::agent_win::com_init(false);
        let one = |p: &String| -> Result<IStorageItem> {
            let h = HSTRING::from(p.as_str());
            if Path::new(p).is_dir() { StorageFolder::GetFolderFromPathAsync(&h)?.get()?.cast() } else { StorageFile::GetFileFromPathAsync(&h)?.get()?.cast() }
        };
        let r: Result<Vec<_>> = paths.iter().map(one).collect();
        say(Msg::Shelf(r.map_or_else(|e| { crate::log(&format!("shelf share: {e}")); News::NoShare }, |v| News::Share(Items(v)))));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("omega-shelf-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    fn s(p: &Path) -> String { p.to_string_lossy().into_owned() }

    #[test]
    fn a_zip_keeps_every_file_and_overwrites_nothing() {
        let d = dir("zip");
        for x in ["a", "b", "b/Pasta ção"] { std::fs::create_dir_all(d.join(x)).unwrap(); }
        for (p, t) in [("a/ação 🎮.txt", "um"), ("b/ação 🎮.txt", "dois"), ("b/Pasta ção/x.txt", "tres"), ("a/Arquivos.zip", "meu")] { std::fs::write(d.join(p), t).unwrap(); }
        let out = zip_all(&[s(&d.join("a/ação 🎮.txt")), s(&d.join("b/ação 🎮.txt")), s(&d.join("b/Pasta ção"))]).unwrap();
        assert_eq!(out, d.join("a/Arquivos (2).zip"));
        assert_eq!(std::fs::read_to_string(d.join("a/Arquivos.zip")).unwrap(), "meu");
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut got = |n: &str| io::read_to_string(z.by_name(n).unwrap()).unwrap();
        assert_eq!((got("ação 🎮.txt"), got("ação 🎮 (2).txt"), got("Pasta ção/x.txt")), ("um".into(), "dois".into(), "tres".into()));
        // a folder zipped into itself doesn't swallow its own zip; a missing file leaves nothing behind
        assert!(zip_all(&[s(&d.join("a/ação 🎮.txt")), s(&d.join("a"))]).is_ok());
        let n = std::fs::read_dir(d.join("b")).unwrap().count();
        assert!(zip_all(&[s(&d.join("b/ação 🎮.txt")), s(&d.join("b/sumiu"))]).is_err());
        assert_eq!(std::fs::read_dir(d.join("b")).unwrap().count(), n);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn images_convert_shrink_and_keep_the_original() {
        crate::agent_win::com_init(false);
        let (d, f) = (dir("img"), factory().unwrap());
        // a 2400x1200 PNG: left half red, right half clear
        let src = d.join("foto.png");
        let px: Vec<u8> = (0..2400 * 1200).flat_map(|i| if i % 2400 < 1200 { [0, 0, 255, 255] } else { [0; 4] }).collect();
        unsafe {
            let st = f.CreateStream().unwrap();
            st.InitializeFromFilename(&HSTRING::from(src.as_path()), GENERIC_WRITE.0).unwrap();
            let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
            enc.Initialize(&st, WICBitmapEncoderNoCache).unwrap();
            let mut fr = None;
            enc.CreateNewFrame(&mut fr, std::ptr::null_mut()).unwrap();
            let fr = fr.unwrap();
            fr.Initialize(None).unwrap();
            let b = f.CreateBitmapFromMemory(2400, 1200, &GUID_WICPixelFormat32bppBGRA, 9600, &px).unwrap();
            fr.WriteSource(&b, std::ptr::null()).unwrap();
            fr.Commit().unwrap();
            enc.Commit().unwrap();
        }
        let before = std::fs::read(&src).unwrap();
        let read = |p: &Path| unsafe {
            let fr = f.CreateDecoderFromFilename(&HSTRING::from(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap().GetFrame(0).unwrap();
            let b = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &fr).unwrap();
            let (mut w, mut h) = (0, 0);
            b.GetSize(&mut w, &mut h).unwrap();
            let mut px = vec![0u8; (w * h * 4) as usize];
            b.CopyPixels(std::ptr::null(), w * 4, &mut px).unwrap();
            let at = |x: u32| { let i = ((h / 2 * w + x) * 4) as usize; [px[i], px[i + 1], px[i + 2], px[i + 3]] };
            (w, h, at(w / 4), at(w * 3 / 4))
        };
        let jpg = image(&f, &s(&src), Img::Jpg).unwrap().unwrap();
        let (w, h, l, r) = read(&jpg);
        assert_eq!((jpg.file_name().unwrap().to_str().unwrap(), w, h, r), ("foto.jpg", 2400, 1200, [255; 4]), "clear becomes white");
        assert!(l[2] > 245 && l[0] < 10, "red stays red: {l:?}");
        let small = image(&f, &s(&src), Img::Small).unwrap().unwrap();
        assert_eq!((small.file_name().unwrap().to_str().unwrap(), read(&small)), ("foto (menor).png", (1920, 960, [0, 0, 255, 255], [0; 4])), "transparency kept");
        assert_eq!(image(&f, &s(&small), Img::Small).unwrap(), None);
        assert!(image(&f, &s(&d.join("nao.png")), Img::Jpg).is_err());
        assert_eq!(std::fs::read(&src).unwrap(), before);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn what_is_dragged_out_reads_back_as_the_same_files() {
        unsafe { OleInitialize(None).unwrap(); }
        let d = dir("data");
        let v: Vec<String> = ["ação 🎮.txt", "sub"].iter().map(|n| s(&d.join(n))).collect();
        std::fs::write(&v[0], "x").unwrap();
        std::fs::create_dir(&v[1]).unwrap();
        // the shell gives long names back for a short one (GitHub's temp folder is RUNNER~1): the same files all the same
        let real = |v: &[String]| v.iter().map(|p| std::fs::canonicalize(p).unwrap()).collect::<Vec<_>>();
        assert_eq!(real(&crate::drop::files(&data(&v).unwrap())), real(&v));
        assert!(data(&[s(&d.join("sumiu"))]).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn sizes_names_and_padding() {
        assert_eq!((shrink(4000, 3000, 1920), shrink(1080, 1920, 1920), shrink(5000, 1, 1920)), (Some((1920, 1440)), None, Some((1920, 1))));
        assert_eq!(flatten(&[0, 0, 255, 255, 0, 0, 0, 0, 9, 9, 9, 255], 3), [0, 0, 255, 255, 255, 255, 9, 9, 9, 0, 0, 0]);
        let mut u = HashSet::new();
        assert_eq!([once("a.txt", &mut u), once("A.txt", &mut u), once("a", &mut u)], ["a.txt", "A (2).txt", "a"]);
    }
}
