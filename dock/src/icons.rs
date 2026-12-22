//! The WebView2 dock's icons (shared.js ICON, tray.js NET, tray.html), as SVG for Direct2D's SVG renderer: the same
//! drawings, now without a browser. `currentColor` is replaced by the colour each use asks for.

const STROKE: &str = r#"fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round""#;
const STROKE2: &str = r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round""#;
const STROKE25: &str = r#"fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round""#;
const FILL: &str = r#"fill="currentColor" stroke="none""#;

fn wrap(attrs: &str, body: &str) -> String { format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" {attrs}>{body}</svg>"#) }

/// An icon by name; None for an unknown name.
const STROKE16: &str = r#"fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round""#;
pub fn svg(name: &str) -> Option<String> {
    let (attrs, body) = match name {
        // the Omega logo (brand/logo): the pixel Ω
        "omega" => (r#"fill="currentColor" shape-rendering="crispEdges""#, r#"<path d="M6 0h12v3h-12ZM3 3h18v3h-18ZM0 6h6v3h-6ZM18 6h6v3h-6ZM0 9h6v3h-6ZM18 9h6v3h-6ZM0 12h6v3h-6ZM18 12h6v3h-6ZM3 15h6v3h-6ZM15 15h6v3h-6ZM6 18h3v3h-3ZM15 18h3v3h-3ZM0 21h9v3h-9ZM15 21h9v3h-9Z"/>"#),
        "start" => (FILL, r#"<rect x="3" y="3" width="8.4" height="8.4" rx="1.6"/><rect x="12.6" y="3" width="8.4" height="8.4" rx="1.6"/><rect x="3" y="12.6" width="8.4" height="8.4" rx="1.6"/><rect x="12.6" y="12.6" width="8.4" height="8.4" rx="1.6"/>"#),
        // the Ajustes' screens (the old customization page's own side-menu icons)
        "aj-star" => (STROKE16, r#"<path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/>"#),
        "aj-dock" => (STROKE16, r#"<rect x="2.5" y="13.5" width="19" height="7" rx="3.5"/><rect x="6" y="15.6" width="2.8" height="2.8" rx=".8"/><rect x="10.6" y="15.6" width="2.8" height="2.8" rx=".8"/><rect x="15.2" y="15.6" width="2.8" height="2.8" rx=".8"/><path d="M8 9.5h8M12 9.5V4.5M9.5 7 12 4.5 14.5 7"/>"#),
        "aj-battery" => (STROKE16, r#"<rect x="2.5" y="7" width="17" height="10" rx="2.5"/><path d="M21.5 10.5v3"/><path fill="currentColor" stroke="none" d="M5.5 10h7v4h-7z"/>"#),
        "aj-memory" => (STROKE16, r#"<rect x="2.5" y="6.5" width="19" height="9" rx="1.5"/><path d="M6 9.5h2.5v3H6zM10.75 9.5h2.5v3h-2.5zM15.5 9.5H18v3h-2.5zM5 15.5v3M8.5 15.5v3M12 15.5v3M15.5 15.5v3M19 15.5v3"/>"#),
        "aj-console" => (STROKE16, r#"<path d="M7.5 7.5h9a5 5 0 0 1 4.8 6.4l-.9 3a2.6 2.6 0 0 1-4.4 1l-1.8-2h-4.4l-1.8 2a2.6 2.6 0 0 1-4.4-1l-.9-3a5 5 0 0 1 4.8-6.4z"/><path d="M7.5 10.5v3M6 12h3"/><circle fill="currentColor" stroke="none" cx="15.5" cy="11" r=".9"/><circle fill="currentColor" stroke="none" cx="17.5" cy="13" r=".9"/>"#),
        "aj-games" => (STROKE16, r#"<path d="M4.2 17.5a8.5 8.5 0 1 1 15.6 0"/><path d="M12 13.5 15.8 9"/><circle fill="currentColor" stroke="none" cx="12" cy="13.5" r="1.6"/><path d="M6.8 12.2l.9.4M12 6.5v1M17.2 12.2l-.9.4"/>"#),
        "aj-audio" => (STROKE16, r#"<path d="M4 9.5h3l4.5-4v13L7 14.5H4z"/><path d="M15 9a4 4 0 0 1 0 6M17.8 6.5a7.5 7.5 0 0 1 0 11"/>"#),
        "aj-bell" => (STROKE16, r#"<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0"/>"#),
        "aj-live" => (STROKE16, r#"<path d="M3.5 17.5l5-6 4 3.5 7-9"/><path d="M15.5 6h4v4"/>"#),
        "aj-windows" => (FILL, r#"<rect x="4" y="4" width="7.4" height="7.4" rx="1.4"/><rect x="12.6" y="4" width="7.4" height="7.4" rx="1.4"/><rect x="4" y="12.6" width="7.4" height="7.4" rx="1.4"/><rect x="12.6" y="12.6" width="7.4" height="7.4" rx="1.4"/>"#),
        "aj-adv" => (STROKE16, r#"<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#),
        // the deck's Configurações (Windows' own settings): one per section
        "w-system" => (STROKE16, r#"<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20h6M12 16.5V20"/>"#),
        "w-brush" => (STROKE16, r#"<path d="M14.5 4.5l5 5-8 8-5-5z"/><path d="M6.5 12.5c-2 0-3 1.5-3 3.5s-.5 3.5-1 4c3 0 6-1 6-4"/>"#),
        "w-apps" => (STROKE16, r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>"#),
        "w-user" => (STROKE16, r#"<circle cx="12" cy="8.5" r="3.8"/><path d="M4.5 20c1-4 4-6 7.5-6s6.5 2 7.5 6"/>"#),
        "w-clock" => (STROKE16, r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7v5l3.5 2"/>"#),
        "w-access" => (STROKE16, r#"<circle cx="12" cy="4.8" r="1.8"/><path d="M5 8.5l7 1.5 7-1.5M12 10v4.5l-3 6M12 14.5l3 6"/>"#),
        "w-shield" => (STROKE16, r#"<path d="M12 3l7.5 3v5.5c0 4.5-3.2 8-7.5 9.5-4.3-1.5-7.5-5-7.5-9.5V6z"/>"#),
        "w-update" => (STROKE16, r#"<path d="M19.5 12a7.5 7.5 0 0 1-13 5.1M4.5 12a7.5 7.5 0 0 1 13-5.1"/><path d="M17.5 3.5v3.4h-3.4M6.5 20.5v-3.4h3.4"/>"#),
        "w-wifi" => (STROKE16, r#"<path d="M3 9.5a13 13 0 0 1 18 0M6 12.8a8.5 8.5 0 0 1 12 0M9 16a4 4 0 0 1 6 0"/><circle fill="currentColor" stroke="none" cx="12" cy="19" r="1.3"/>"#),
        "w-bt" => (STROKE16, r#"<path d="M7 7.5l10 9-5 4.5V3l5 4.5-10 9"/>"#),
        "chevron" => (STROKE2, r#"<path d="M9 5.5l6.5 6.5L9 18.5"/>"#),
        "chevron-left" => (STROKE2, r#"<path d="M15 5.5L8.5 12l6.5 6.5"/>"#),
        // the Recycle Bin: a plain open basket (its fill is liquid drawn under it, bin.rs)
        "basket" => (r#"fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round""#, r#"<path d="M3.6 6.5h16.8"/><path d="M5.3 6.5l1.25 12.55c.11 1.1 1.03 1.95 2.14 1.95h6.62c1.1 0 2.03-.85 2.14-1.95L18.7 6.5"/>"#),
        "trash" => (r#"fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round""#, r#"<path d="M4 6.5h16M9.5 6.5V4.8c0-.7.6-1.3 1.3-1.3h2.4c.7 0 1.3.6 1.3 1.3v1.7"/><path d="M6 6.5l1 12.7c.1 1 .9 1.8 1.9 1.8h6.2c1 0 1.8-.8 1.9-1.8l1-12.7"/>"#),
        "trash-full" => (r#"fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round""#, r#"<path d="M4 6.5h16M9.5 6.5V4.8c0-.7.6-1.3 1.3-1.3h2.4c.7 0 1.3.6 1.3 1.3v1.7"/><path d="M6 6.5l1 12.7c.1 1 .9 1.8 1.9 1.8h6.2c1 0 1.8-.8 1.9-1.8l1-12.7"/><path d="M9.5 10.5l1.2 6.5M14.5 10.5l-1.2 6.5M12 10v7"/>"#),
        "more" => (STROKE2, r#"<path d="m6 14 6-6 6 6"/>"#),
        "less" => (STROKE2, r#"<path d="m6 10 6 6 6-6"/>"#),
        "drive" => (STROKE2, r#"<rect x="7" y="9.5" width="10" height="11.5" rx="2.2"/><path d="M9 9.5V3.5h6v6"/>"#),
        "capture" => (STROKE, r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3" stroke-dasharray="2.6 2.4"/><circle cx="17.5" cy="16.5" r="2.4" fill="currentColor" stroke="none"/>"#),
        "headphones" => (STROKE, r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="5" height="7" rx="2"/><rect x="16" y="14" width="5" height="7" rx="2"/>"#),
        "mouse" => (STROKE, r#"<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>"#),
        "keyboard" => (STROKE, r#"<rect x="2.5" y="6" width="19" height="12" rx="3"/><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10"/>"#),
        "gamepad" => (STROKE, r#"<path d="M6 9h4M8 7v4M15 10h.01M18 12h.01"/><path d="M17.3 5H6.7a4 4 0 0 0-3.9 3.2L2 14a3 3 0 0 0 5.2 2.4L9 14h6l1.8 2.4A3 3 0 0 0 22 14l-.8-5.8A4 4 0 0 0 17.3 5Z"/>"#),
        "pen" => (STROKE, r#"<path d="M15 4l5 5L9 20H4v-5Z"/>"#),
        "phone" => (STROKE, r#"<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18h2"/>"#),
        "device" => (STROKE, r#"<rect x="4" y="7" width="14" height="10" rx="2.5"/><path d="M21 11v2"/>"#),
        "bolt" => (FILL, r#"<path d="M13 2 4 14h7l-1 8 9-12h-7Z"/>"#),
        "bluetooth" => (STROKE, r#"<path d="m7 7 10 10-5 5V2l5 5L7 17"/>"#),
        "play" => (FILL, r#"<path d="M7 4.5v15a1 1 0 0 0 1.5.9l12-7.5a1 1 0 0 0 0-1.8l-12-7.5A1 1 0 0 0 7 4.5Z"/>"#),
        "pause" => (FILL, r#"<rect x="6" y="4" width="4" height="16" rx="1.2"/><rect x="14" y="4" width="4" height="16" rx="1.2"/>"#),
        "next" => (FILL, r#"<path d="M5 5.2v13.6a1 1 0 0 0 1.56.83l10-6.8a1 1 0 0 0 0-1.66l-10-6.8A1 1 0 0 0 5 5.2Z"/><rect x="17.4" y="4.5" width="2.8" height="15" rx="1.2"/>"#),
        "prev" => (FILL, r#"<path d="M19 5.2v13.6a1 1 0 0 1-1.56.83l-10-6.8a1 1 0 0 1 0-1.66l10-6.8A1 1 0 0 1 19 5.2Z"/><rect x="3.8" y="4.5" width="2.8" height="15" rx="1.2"/>"#),
        "volume" => (STROKE, r#"<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11"/>"#),
        "mute" => (STROKE, r#"<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="m16 10 4 4M20 10l-4 4"/>"#),
        "music" => (STROKE, r#"<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>"#),
        "sun" => (STROKE, r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"#),
        "screen" => (STROKE, r#"<rect x="3" y="4.5" width="18" height="12" rx="2.5"/><path d="M8.5 20h7M12 16.5V20"/>"#),
        "check" => (STROKE, r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#),
        "close" => (STROKE2, r#"<path d="M6 6l12 12M18 6 6 18"/>"#),
        // the floating notes (notes.rs): the dock's button, a new note, a list
        "note" => (STROKE, r#"<path d="M5.5 4.5h13a1 1 0 0 1 1 1V14l-5.5 5.5h-8.5a1 1 0 0 1-1-1v-13a1 1 0 0 1 1-1z"/><path d="M14 19.5V15a1 1 0 0 1 1-1h4.5M8.5 9h7M8.5 12.5h4"/>"#),
        "mic" => (STROKE, r#"<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>"#),
        "mic-off" => (STROKE, r#"<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3M4 4l16 16"/>"#),
        // the shelf (shelf_ui.rs): an open tray, empty or with something in it
        "shelf" => (STROKE, r#"<path d="M4 13.5 6.4 6a1.6 1.6 0 0 1 1.5-1.1h8.2A1.6 1.6 0 0 1 17.600 6L20 13.500V17.500a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM4 13.500h4.500l1.300 2.300h4.400l1.300-2.300H20"/>"#),
        "shelf-full" => (STROKE, r#"<path d="M4 13.500h4.500l1.300 2.300h4.400l1.300-2.300H20V17.500a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM4 13.500l1.200-3.800M20 13.500l-1.200-3.800"/><path fill="currentColor" d="M8.500 4h7v6.500h-7z"/>"#),
        "zip" => (STROKE, r#"<path d="M6.500 3.500h11a1.500 1.500 0 0 1 1.500 1.500v14a1.500 1.500 0 0 1-1.500 1.500h-11A1.500 1.500 0 0 1 5 19V5a1.500 1.500 0 0 1 1.500-1.500zM12 4v1.500M12 8v1.500"/><rect x="10.200" y="12" width="3.600" height="5" rx="1.200"/>"#),
        "copy" => (STROKE, r#"<rect x="8.500" y="8.500" width="11" height="11" rx="2.500"/><path d="M5.500 15.500a1.500 1.500 0 0 1-1-1.400V6.500a2 2 0 0 1 2-2h7.600a1.500 1.500 0 0 1 1.400 1"/>"#),
        "share" => (STROKE, r#"<path d="M20 4 10.500 13.500M20 4l-6 16-3.500-6.500L4 10z"/>"#),
        // the menus
        "window" => (STROKE, r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M3.5 9.5h17"/>"#),
        "pin" => (STROKE, r#"<path d="M9 4h6l-.8 6 3.3 3.5H6.5L9.8 10zM12 13.5V20"/>"#),
        "unpin" => (STROKE, r#"<path d="M9 4h6l-.8 6 3.3 3.5H6.5L9.8 10zM12 13.5V20M4 4l16 16"/>"#),
        "image" => (STROKE, r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><circle cx="8.8" cy="9.6" r="1.6"/><path d="m4.5 17.5 5-4.6 3.4 3 3-2.6 4 3.6"/>"#),
        "lock" => (STROKE, r#"<rect x="5" y="10.5" width="14" height="9.5" rx="2.5"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/>"#),
        "moon" => (STROKE, r#"<path d="M19.5 14.2A8 8 0 0 1 9.8 4.5a8 8 0 1 0 9.7 9.7z"/>"#),
        "exit" => (STROKE, r#"<path d="M13.5 4.5H7a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h6.5M10.5 12H20M16.5 8.5 20 12l-3.5 3.5"/>"#),
        "plus" => (STROKE2, r#"<path d="M12 5v14M5 12h14"/>"#),
        "box" => (STROKE2, r#"<rect x="3.5" y="3.5" width="17" height="17" rx="5"/>"#),
        // the notes (notes.rs)
        "bold" => (STROKE25, r#"<path d="M7.500 5h5.700a3.400 3.400 0 0 1 0 6.800H7.500zM7.500 11.800h6.600a3.600 3.600 0 0 1 0 7.200H7.500z"/>"#),
        "italic" => (STROKE2, r#"<path d="M10 5h8M6 19h8M14 5l-4 14"/>"#),
        "underline" => (STROKE2, r#"<path d="M7 4.500v6.500a5 5 0 0 0 10 0V4.500M5.500 20h13"/>"#),
        "marker" => (STROKE, r#"<path d="M9 13.500 16.200 5a1.600 1.600 0 0 1 2.300-.1l1.300 1.200a1.600 1.600 0 0 1 .1 2.300L12.500 16.800l-4.200.900zM4 20.500h16"/>"#),
        "bullets" => (STROKE2, r#"<path d="M10 6.500h10M10 12h10M10 17.500h10M4.800 6.500h.01M4.800 12h.01M4.800 17.500h.01"/>"#),
        "dots" => (STROKE25, r#"<path d="M5.500 12h.01M12 12h.01M18.500 12h.01"/>"#),
        "twin" => (STROKE, r#"<rect x="8.500" y="8.500" width="11" height="11" rx="2.500"/><path d="M5.500 15.500a1.500 1.500 0 0 1-1-1.400V6.500a2 2 0 0 1 2-2h7.600a1.500 1.500 0 0 1 1.400 1M14 11.500v5M11.500 14h5"/>"#),
        "sweep" => (STROKE, r#"<path d="M4 7h9M4 12.500h6M4 18h5M13 16.500l2.300 2.300 4.700-5"/>"#),
        "undo" => (STROKE2, r#"<path d="M8.500 5 4.500 9l4 4M5 9h9a5.200 5.200 0 0 1 0 10.400h-3"/>"#),
        "checklist" => (STROKE2, r#"<path d="m4 6.5 1.5 1.5L8.5 5M4 15.5l1.5 1.5 3-3M12 7h8M12 16h8"/>"#),
        // pendências (pendencias.rs): a download arriving, a window asking for you
        "download" => (STROKE2, r#"<path d="M12 4v11M7 10.5l5 5 5-5M5 19.5h14"/>"#),
        "attn" => (STROKE2, r#"<path d="M12 7v6"/><circle cx="12" cy="17" r=".6"/><circle cx="12" cy="12" r="9"/>"#),
        // the Omega Start panel
        "search" => (STROKE2, r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/>"#),
        "gear" => (STROKE, r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z"/>"#),
        "folder" => (STROKE, r#"<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/>"#),
        "power" => (STROKE2, r#"<path d="M12 3v8"/><path d="M6.4 6.4a8 8 0 1 0 11.2 0"/>"#),
        "ethernet" => (STROKE, r#"<rect x="3" y="4" width="18" height="12" rx="2.5"/><path d="M8 20h8M12 16v4M7 9h2M11 9h2M15 9h2"/>"#),
        "net-off" => (STROKE, r#"<path d="M2.5 9.5a14 14 0 0 1 5-2.9M12 5.5a14 14 0 0 1 9.5 4M8.5 16a5 5 0 0 1 5.7-1M12 19.5h.01M3 3l18 18"/>"#),
        _ => return wifi(name),
    };
    Some(wrap(attrs, body))
}

/// tray.js NET.wifi(bars): the arcs above the signal strength faded to 28%. Name "wifi0".."wifi3".
fn wifi(name: &str) -> Option<String> {
    let bars: usize = name.strip_prefix("wifi")?.parse().ok().filter(|b| *b <= 3)?;
    let arcs = [r#"<path d="M12 19.5h.01"/>"#, r#"<path d="M8.5 16a5 5 0 0 1 7 0"/>"#, r#"<path d="M5.5 12.8a9.5 9.5 0 0 1 13 0"/>"#, r#"<path d="M2.5 9.5a14 14 0 0 1 19 0"/>"#];
    let body: String = arcs.iter().enumerate().map(|(i, p)| if i <= bars { p.to_string() } else { p.replace("<path", r#"<path opacity=".28""#) }).collect();
    Some(wrap(STROKE, &body))
}

/// shared.js outName: "Fones de ouvido (QCY H4)" -> "QCY H4", "LG HDR 4K (NVIDIA ...)" -> "LG HDR 4K".
pub fn out_name(n: &str) -> String {
    let lower = n.to_lowercase();
    for p in ["fones de ouvido", "fone de ouvido com microfone", "fone de ouvido", "headphones", "headphone", "headset"] {
        if lower.starts_with(p) {
            if let (Some(a), true) = (n.find('('), n.ends_with(')')) {
                return n[a + 1..n.len() - 1].trim().to_owned();
            }
        }
    }
    let short = match (n.find(" ("), n.ends_with(')')) { (Some(a), true) => n[..a].trim(), _ => n.trim() };
    if short.is_empty() { n.to_owned() } else { short.to_owned() }
}

/// shared.js outIcon: headphones / screen / speaker by the device's name.
pub fn out_icon(n: &str) -> &'static str {
    let l = n.to_lowercase();
    let any = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
    if any(&["fone", "headphone", "headset", "buds", "airpods", "qcy", "jbl", "sony wh", "hands-free"]) { "headphones" }
    else if any(&["hdmi", "monitor", "display", "nvidia", "amd high definition", "lg ", "samsung", "dell", "aoc", "benq"]) { "screen" }
    else { "volume" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_used_by_the_dock_exists() {
        for n in ["bold", "italic", "underline", "marker", "bullets", "dots", "twin", "sweep", "undo", "mic", "mic-off", "window", "pin", "unpin", "image", "lock", "moon", "exit", "next", "prev", "w-system", "w-brush", "w-apps", "w-user", "w-clock", "w-access", "w-shield", "w-update", "w-wifi", "w-bt", "aj-star", "aj-dock", "aj-battery", "aj-memory", "aj-console", "aj-games", "aj-audio", "aj-bell", "aj-live", "aj-windows", "aj-adv", "chevron", "chevron-left", "start", "basket", "trash", "trash-full", "more", "less", "drive", "capture", "headphones", "mouse", "keyboard", "gamepad", "pen", "phone", "device", "bolt", "bluetooth", "play", "pause", "volume", "mute", "music", "sun", "screen", "check", "ethernet", "net-off", "wifi0", "wifi3"] {
            let s = svg(n).unwrap_or_else(|| panic!("{n}"));
            assert!(s.starts_with("<svg xmlns") && s.ends_with("</svg>"));
        }
        assert!(svg("wifi4").is_none() && svg("nope").is_none());
        assert_eq!(svg("wifi1").unwrap().matches("opacity").count(), 2);
    }

    #[test]
    fn output_names_and_icons_like_shared_js() {
        assert_eq!(out_name("Fones de ouvido (QCY H4)"), "QCY H4");
        assert_eq!(out_name("LG HDR 4K (NVIDIA High Definition Audio)"), "LG HDR 4K");
        assert_eq!(out_name("Alto-falantes"), "Alto-falantes");
        assert_eq!(out_icon("Fones de ouvido (QCY H4)"), "headphones");
        assert_eq!(out_icon("LG HDR 4K (NVIDIA High Definition Audio)"), "screen");
        assert_eq!(out_icon("Alto-falantes (Realtek)"), "volume");
    }
}
