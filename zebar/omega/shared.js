// Shared bits for the Omega dock.

// Friendly names for devices whose firmware reports generic names. Key = device id from omega-battery.exe.
export const ALIASES = { '25a7:fa7b': 'Mouse', '25a7:fa7c': 'Mouse 2' };
export const LOW = 20;

export const $ = (id) => document.getElementById(id);


const svg = (d, fill = false) =>
  `<svg viewBox="0 0 24 24" fill="${fill ? 'currentColor' : 'none'}" stroke="${fill ? 'none' : 'currentColor'}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
export const ICON = {
  headphones: svg('<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="5" height="7" rx="2"/><rect x="16" y="14" width="5" height="7" rx="2"/>'),
  mouse: svg('<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>'),
  keyboard: svg('<rect x="2.5" y="6" width="19" height="12" rx="3"/><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10"/>'),
  gamepad: svg('<path d="M6 9h4M8 7v4M15 10h.01M18 12h.01"/><path d="M17.3 5H6.7a4 4 0 0 0-3.9 3.2L2 14a3 3 0 0 0 5.2 2.4L9 14h6l1.8 2.4A3 3 0 0 0 22 14l-.8-5.8A4 4 0 0 0 17.3 5Z"/>'),
  pen: svg('<path d="M15 4l5 5L9 20H4v-5Z"/>'),
  phone: svg('<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18h2"/>'),
  device: svg('<rect x="4" y="7" width="14" height="10" rx="2.5"/><path d="M21 11v2"/>'),
  bolt: svg('<path d="M13 2 4 14h7l-1 8 9-12h-7Z"/>', true),
  low: svg('<rect x="2" y="7" width="17" height="10" rx="2.5"/><path d="M22 11v2M6 10v4"/>'),
  bluetooth: svg('<path d="m7 7 10 10-5 5V2l5 5L7 17"/>'),
  play: svg('<path d="M7 4.5v15a1 1 0 0 0 1.5.9l12-7.5a1 1 0 0 0 0-1.8l-12-7.5A1 1 0 0 0 7 4.5Z"/>', true),
  pause: svg('<rect x="6" y="4" width="4" height="16" rx="1.2"/><rect x="14" y="4" width="4" height="16" rx="1.2"/>', true),
  next: svg('<path d="M5 5.5v13a1 1 0 0 0 1.6.8l8.5-6.5a1 1 0 0 0 0-1.6L6.6 4.7A1 1 0 0 0 5 5.5Z"/><rect x="17" y="5" width="2.5" height="14" rx="1"/>', true),
  prev: svg('<path d="M19 5.5v13a1 1 0 0 1-1.6.8l-8.5-6.5a1 1 0 0 1 0-1.6l8.5-6.5a1 1 0 0 1 1.6.8Z"/><rect x="4.5" y="5" width="2.5" height="14" rx="1"/>', true),
  volume: svg('<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11"/>'),
  mute: svg('<path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4Z"/><path d="m16 10 4 4M20 10l-4 4"/>'),
  music: svg('<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>'),
  sun: svg('<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>'),
  moon: svg('<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z"/>'),
  cloud: svg('<path d="M17.5 19H8a5 5 0 1 1 1.1-9.9A6 6 0 0 1 20.6 12 3.5 3.5 0 0 1 17.5 19Z"/>'),
  rain: svg('<path d="M17.5 15H8a5 5 0 1 1 1.1-9.9A6 6 0 0 1 20.6 8 3.5 3.5 0 0 1 17.5 15Z"/><path d="M8 18l-1 3M12 18l-1 3M16 18l-1 3"/>'),
  storm: svg('<path d="M17.5 15H8a5 5 0 1 1 1.1-9.9A6 6 0 0 1 20.6 8 3.5 3.5 0 0 1 17.5 15Z"/><path d="m13 16-3 4h4l-2 3"/>'),
  snow: svg('<path d="M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9"/>'),
  screen: svg('<rect x="3" y="4.5" width="18" height="12" rx="2.5"/><path d="M8.5 20h7M12 16.5V20"/>'),
  check: svg('<path d="m5 12.5 4.5 4.5L19 7.5"/>'),
};

// Audio outputs: short names and an icon per kind ("Fones de ouvido (QCY H4)" → "QCY H4", "LG HDR 4K (NVIDIA …)" → "LG HDR 4K").
export const outName = (n = '') => {
  const inner = n.match(/^(?:fones? de ouvido|headphones?|headset|fone de ouvido com microfone)\s*\((.+)\)$/i);
  return (inner ? inner[1] : n.replace(/\s*\(.*\)\s*$/, '')) || n;
};
export const outIcon = (n = '') => (/fone|headphone|headset|buds|airpods|qcy|jbl|sony wh|hands-free/i.test(n) ? ICON.headphones
  : /hdmi|monitor|display|nvidia|amd high definition|intel.*display|lg |samsung|dell|aoc|benq/i.test(n) ? ICON.screen : ICON.volume);

export const color = (lvl) => (lvl == null ? 'var(--text-3)' : lvl > 40 ? 'var(--text)' : lvl > LOW ? 'var(--amber)' : 'var(--red)');

// Circular gauge; pathLength=100 lets the dash offset be the percentage directly.
export function ringSvg(level, size, stroke) {
  const c = size / 2, r = c - stroke / 2 - 0.5;
  return `<svg viewBox="0 0 ${size} ${size}" style="transform:rotate(-90deg)"><circle class="track" cx="${c}" cy="${c}" r="${r}" stroke-width="${stroke}"/>` +
    `<circle class="val" cx="${c}" cy="${c}" r="${r}" stroke-width="${stroke}" pathLength="100" stroke-dasharray="100" stroke-dashoffset="${100 - (level ?? 0)}"/></svg>`;
}

// ---------- colour from artwork / time of day (tints the equalizer) ----------
export function setAura(el, cols) { ['--g1', '--g2', '--g3'].forEach((k, i) => el.style.setProperty(k, cols[i])); }


// Time-of-day palettes, after the references: warm cream/amber with a cool highlight by day (aurō), indigo/violet at night.
export function timePalette(date = new Date()) {
  const h = date.getHours();
  if (h >= 6 && h < 17) return ['hsl(30 100% 62%)', 'hsl(200 45% 72%)', 'hsl(38 100% 82%)'];
  if (h >= 17 && h < 20) return ['hsl(14 95% 60%)', 'hsl(330 75% 62%)', 'hsl(36 100% 70%)'];
  return ['hsl(252 85% 62%)', 'hsl(276 70% 58%)', 'hsl(236 70% 52%)'];
}

// Palette from a hashed string (media without artwork).
export function hashPalette(s) {
  let h = 0; for (const c of s) h = (h * 31 + c.charCodeAt(0)) | 0;
  h = Math.abs(h) % 360;
  return [`hsl(${h} 90% 62%)`, `hsl(${(h + 40) % 360} 80% 60%)`, `hsl(${(h + 330) % 360} 85% 66%)`];
}

// Three vivid colours from an image (album art): hue buckets weighted by saturation and mid-lightness.
// Returns null for grey/black artwork so the caller can fall back.
export async function imagePalette(src) {
  const img = new Image(); img.src = src; await img.decode();
  const c = new OffscreenCanvas(24, 24), x = c.getContext('2d');
  x.drawImage(img, 0, 0, 24, 24);
  const d = x.getImageData(0, 0, 24, 24).data;
  const bins = Array.from({ length: 12 }, () => ({ w: 0, r: 0, g: 0, b: 0 }));
  for (let i = 0; i < d.length; i += 4) {
    const r = d[i], g = d[i + 1], b = d[i + 2], max = Math.max(r, g, b), min = Math.min(r, g, b);
    const l = (max + min) / 510, s = max === min ? 0 : (max - min) / (255 - Math.abs(max + min - 255));
    if (l < 0.07 || l > 0.96 || s < 0.15) continue;
    const hue = max === r ? ((g - b) / (max - min) + 6) % 6 : max === g ? (b - r) / (max - min) + 2 : (r - g) / (max - min) + 4;
    const w = s * s * (1 - Math.abs(l - 0.55)), bin = bins[Math.floor(hue * 2) % 12];
    bin.w += w; bin.r += r * w; bin.g += g * w; bin.b += b * w;
  }
  const top = bins.filter((b) => b.w > 0).sort((a, b) => b.w - a.w).slice(0, 3);
  if (!top.length || top[0].w < 1.5) return null;
  const cols = top.map((b) => vivid(b.r / b.w, b.g / b.w, b.b / b.w));
  while (cols.length < 3) cols.push(cols[cols.length - 1]);
  return cols;
}
function vivid(r, g, b) {
  r /= 255; g /= 255; b /= 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2, dlt = max - min;
  const s = dlt ? dlt / (1 - Math.abs(2 * l - 1)) : 0;
  const h = !dlt ? 0 : max === r ? 60 * (((g - b) / dlt + 6) % 6) : max === g ? 60 * ((b - r) / dlt + 2) : 60 * ((r - g) / dlt + 4);
  return `hsl(${Math.round(h)} ${Math.round(Math.max(s, 0.62) * 100)}% ${Math.round(Math.min(Math.max(l, 0.55), 0.7) * 100)}%)`;
}

export const escapeHtml = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

// Zebar when running inside it, otherwise null (browser preview with mock data).
export async function loadZebar() {
  if (!window.__TAURI_INTERNALS__) return null;
  // local bundle (vendor/zebar): right after logon the network may not be up yet, and the widgets must work offline
  try { return await import('./vendor/zebar/zebar.mjs'); } catch (e) { console.error('zebar load failed', e); return null; }
}
