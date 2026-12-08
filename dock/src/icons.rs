//! The WebView2 dock's icons (shared.js ICON, tray.js NET, tray.html), as SVG for Direct2D's SVG renderer: the same
//! drawings, now without a browser. `currentColor` is replaced by the colour each use asks for.

const STROKE: &str = r#"fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round""#;
const STROKE2: &str = r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round""#;
const FILL: &str = r#"fill="currentColor" stroke="none""#;

fn wrap(attrs: &str, body: &str) -> String { format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" {attrs}>{body}</svg>"#) }

/// An icon by name; None for an unknown name.
pub fn svg(name: &str) -> Option<String> {
    let (attrs, body) = match name {
        // the Omega logo (brand/logo): the pixel Ω
        "omega" => (r#"fill="currentColor" shape-rendering="crispEdges""#, r#"<path d="M6 0h12v3h-12ZM3 3h18v3h-18ZM0 6h6v3h-6ZM18 6h6v3h-6ZM0 9h6v3h-6ZM18 9h6v3h-6ZM0 12h6v3h-6ZM18 12h6v3h-6ZM3 15h6v3h-6ZM15 15h6v3h-6ZM6 18h3v3h-3ZM15 18h3v3h-3ZM0 21h9v3h-9ZM15 21h9v3h-9Z"/>"#),
        "start" => (FILL, r#"<rect x="3" y="3" width="8.4" height="8.4" rx="1.6"/><rect x="12.6" y="3" width="8.4" height="8.4" rx="1.6"/><rect x="3" y="12.6" width="8.4" height="8.4" rx="1.6"/><rect x="12.6" y="12.6" width="8.4" height="8.4" rx="1.6"/>"#),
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
        "volume" => (STROKE, r#"<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11"/>"#),
        "mute" => (STROKE, r#"<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="m16 10 4 4M20 10l-4 4"/>"#),
        "music" => (STROKE, r#"<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>"#),
        "sun" => (STROKE, r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"#),
        "screen" => (STROKE, r#"<rect x="3" y="4.5" width="18" height="12" rx="2.5"/><path d="M8.5 20h7M12 16.5V20"/>"#),
        "check" => (STROKE, r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#),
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
        for n in ["start", "trash", "trash-full", "more", "less", "drive", "capture", "headphones", "mouse", "keyboard", "gamepad", "pen", "phone", "device", "bolt", "bluetooth", "play", "pause", "volume", "mute", "music", "sun", "screen", "check", "ethernet", "net-off", "wifi0", "wifi3"] {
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
