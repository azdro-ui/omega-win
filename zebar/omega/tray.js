// Omega dock — one pill at the bottom centre that replaces the taskbar (user, 2026-12-01): start, pinned and open apps,
// now playing, background-app icons, network, sound, clock, battery rings. Its top edge swells softly under the cursor and
// the icons there grow (springs). Hidden with maximized windows / games, back from the bottom edge.
// Owns the omega-battery agent.
import { $, ALIASES, LOW, ICON, color, ringSvg, escapeHtml, loadZebar, outName, outIcon } from './shared.js';
import { spring, animator, stillness } from './spring.js';

const wrap = $('wrap'), pill = $('pill');
const SLOTS = 3;       // battery rings shown in the pill (device name + level in each ring's tooltip)
const EDGE = 16;       // body padding left + right (room for the shadow)
const TIP = 42;        // room above the pill for the hover label
const PANEL_MAX = 440; // the window is always this much taller than the pill: panels, menu and label are revealed by the
                       // window region, never by resizing it (every resize blinked: WebView2 repaints a frame late)
const GAP = 4;         // gap to the screen's bottom edge (= DockBottomGap)
const OUT_MS = 400;    // > the hide transition, then the window itself is hidden (it would eat clicks in that corner)

const svg = (d) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const NET = {
  wifi: (bars) => svg(['<path d="M12 19.5h.01"/>', '<path d="M8.5 16a5 5 0 0 1 7 0"/>', '<path d="M5.5 12.8a9.5 9.5 0 0 1 13 0"/>', '<path d="M2.5 9.5a14 14 0 0 1 19 0"/>']
    .map((p, i) => (i <= bars ? p : p.replace('<path', '<path opacity=".28"'))).join('')),
  ethernet: svg('<rect x="3" y="4" width="18" height="12" rx="2.5"/><path d="M8 20h8M12 16v4M7 9h2M11 9h2M15 9h2"/>'),
  off: svg('<path d="M2.5 9.5a14 14 0 0 1 5-2.9M12 5.5a14 14 0 0 1 9.5 4M8.5 16a5 5 0 0 1 5.7-1M12 19.5h.01M3 3l18 18"/>'),
};
const volIcon = (v, muted) => (muted || v === 0 ? ICON.mute : ICON.volume);

let devices = [], lastArt = null;
const drives = new Map(); // letter -> 'drive' message, for drives that can be ejected
// Command to the agent's stdin. Zebar 3.3.1 bug: its JS ShellProcess.write sends `processId` but the backend's
// shell_write wants `pid`, so write() failed silently (volume/clock clicks did nothing). Send both keys.
function send(cmd) {
  if (!agent) return;
  window.__TAURI_INTERNALS__.invoke('shell_write', { pid: agent.processId, processId: agent.processId, buffer: cmd + '\n' })
    .catch((e) => console.warn('agent write', cmd, e));
}
let win = null, dpi = null, centerX = 0, bottom = 0, agent = null;
let shown = false, hot = false, hovering = false, fullscreen = false, maxed = false, outTimer = 0, onPill = false, lastSf = 1;

const store = {
  get() { try { return JSON.parse(localStorage.getItem('omega.batt') || '{}'); } catch { return {}; } },
  set(v) { try { localStorage.setItem('omega.batt', JSON.stringify(v)); } catch {} },
};
const lastKnown = store.get(); // id -> { level, at }

// ---------- window geometry (anchored bottom-centre) ----------
// `centerX`/`bottom` are captured once at boot; fits run one after another (overlapping fits used to read a half-updated
// window and drift the pill). The window is exactly pill (+ open panel, + label room while hovered): nothing invisible
// above the dock eats clicks.
let fitChain = Promise.resolve(), lastPlace = null;
function fit() { fitChain = fitChain.then(doFit, doFit); return fitChain; }
async function doFit() {
  if (!win) return;
  const sys = $('sys'), snd = $('snd');
  const has = (c) => wrap.classList.contains(c) || wrap.classList.contains(`${c}-measure`);
  const panel = has('sys-open') && sys.childElementCount ? sys : has('snd-open') ? snd : null;
  const w = Math.ceil(Math.max(pill.offsetWidth, panel ? panel.offsetWidth : 0)) + EDGE;
  const h = 54 + GAP + PANEL_MAX; void panel;
  try {
    const sf = await win.scaleFactor(); lastSf = sf;
    const pw = Math.round(w * sf), ph = Math.round(h * sf), x = Math.round(centerX - pw / 2), y = bottom - ph;
    // one atomic move+resize through the agent (two Tauri calls = one frame with the pill out of place: the blink)
    lastPlace = { x, y };
    if (agent) send(`place ${x} ${y} ${pw} ${ph}`);
    else await Promise.all([win.setPosition(new dpi.PhysicalPosition(x, y)), win.setSize(new dpi.LogicalSize(w, h))]);
  } catch (e) { console.warn('fit', e); }
  drawShape(); syncRegion();
}
// The label room above the pill is part of the window only while the cursor is on the pill (or a panel is open): a window
// region, not a resize (resizing on hover blinked: WebView2 repaints a frame late). Outside it, clicks reach the app behind.
// always re-sent: the region is cut to the window's current width, which changes as apps open and close
function syncRegion() {
  const open = ['sys', 'snd', 'ctx'].find((p) => wrap.classList.contains(`${p}-open`) || wrap.classList.contains(`${p}-open-measure`));
  let need = 54 + GAP + (open ? $(open).offsetHeight + 12 : onPill ? TIP : 0);
  send(`region ${Math.max(0, Math.round((54 + GAP + PANEL_MAX - need) * lastSf))}`);
}

// The taskbar re-asserts its z-order over ours when it changes state. The agent moves us back on top with
// SetWindowPos(HWND_TOPMOST): toggling always-on-top here dropped the pill behind the taskbar for a frame (the blink).
function raise() { if (shown) send('raise'); }

// ---------- reveal ----------
async function reveal() {
  clearTimeout(outTimer);
  if (shown) return;
  shown = true;
  renderClock();
  if (win) {
    await fit();
    if (!shown) return; // concealed meanwhile (e.g. a game started): never show a window that should stay hidden
    try { await win.show(); } catch {}
    raise();
  }
  if (perf) { wrap.dataset.state = 'shown'; return; }
  setTimeout(() => { if (shown) wrap.dataset.state = 'shown'; }, 16);
}
function conceal(delay = 350) {
  clearTimeout(outTimer);
  outTimer = setTimeout(() => {
    if (hot || hovering) return;
    shown = false;
    setSysOpen(false); setSndOpen(false); setPanel('ctx-open', false);
    wrap.dataset.state = 'hidden';
    setTimeout(() => { if (!shown && win) win.hide().catch(() => {}); }, OUT_MS);
  }, delay);
}
// Visible on the desktop and over normal windows; out of the way of maximized windows and full-screen games, back from the
// bottom edge (over a full-screen game only after a deliberate 350 ms rest there, reported by the agent).
const syncReveal = () => (hot || hovering || (!maxed && !fullscreen)) ? reveal() : conceal(fullscreen ? 0 : 450);
document.body.addEventListener('mouseenter', () => { hovering = true; syncReveal(); });
document.body.addEventListener('mouseleave', () => { hovering = false; syncReveal(); });

// ---------- the living shape: a soft swell follows the cursor along the top edge; icons under it grow (springs) ----------
const shapeSvg = $('shape'), shapePath = $('shape-path');
const swell = { x: spring(0.3, 0.92), a: spring(0.36, 0.78) };
const BUMP = 7, SIGMA = 54, MAG = 0.26;
let magEls = [];
function measureMag() { const pl = pill.getBoundingClientRect().left; magEls = [...pill.querySelectorAll('.mag')].map((el) => { const r = el.getBoundingClientRect(); return [el, r.left - pl + r.width / 2]; }); }
function drawShape() {
  const W = pill.offsetWidth, H = pill.offsetHeight, R = H / 2, top = BUMP + 2, cx = swell.x.x ?? W / 2, a = Math.max(0, swell.a.x ?? 0);
  const g = (x) => a * Math.exp(-((x - cx) ** 2) / (2 * SIGMA * SIGMA));
  const round = (x) => (x < R ? R - Math.sqrt(Math.max(0, R * R - (R - x) ** 2)) : x > W - R ? R - Math.sqrt(Math.max(0, R * R - (x - W + R) ** 2)) : 0);
  const xs = []; for (let x = 0; x < W; x += 3) xs.push(x); xs.push(W);
  let d = xs.map((x, i) => `${i ? 'L' : 'M'}${x.toFixed(1)} ${(top + round(x) - BUMP * g(x) * Math.min(1, Math.min(x, W - x) / R)).toFixed(2)}`).join('');
  d += xs.reverse().map((x) => `L${x.toFixed(1)} ${(top + H - round(x)).toFixed(2)}`).join('') + 'Z';
  shapeSvg.setAttribute('width', W); shapeSvg.setAttribute('height', H + top); shapeSvg.setAttribute('viewBox', `0 0 ${W} ${H + top}`);
  shapePath.setAttribute('d', d);
  for (const [el, mid] of magEls) { const s = 1 + MAG * g(mid); el.style.transform = s > 1.002 ? `translateY(${(-(s - 1) * 26).toFixed(2)}px) scale(${s.toFixed(3)})` : ''; }
}
const swellAnim = animator(swell, drawShape);
new ResizeObserver(() => { measureMag(); drawShape(); }).observe(pill); // apps / media / icons changing the width redraw the body
pill.addEventListener('mouseenter', (e) => {
  measureMag(); swell.x.set(e.clientX - pill.getBoundingClientRect().left, true);
  onPill = true; syncRegion();
});
pill.addEventListener('mousemove', (e) => {
  swell.x.to = e.clientX - pill.getBoundingClientRect().left; swell.a.set(1);
  if (stillness()) swellAnim.snap(); else swellAnim.kick();
  showTip(e.target.closest('[data-tip]'));
  previewHover(e.target.closest('.app'));
});
pill.addEventListener('mouseleave', () => {
  swell.a.set(0); if (stillness()) swellAnim.snap(); else swellAnim.kick();
  showTip(null); previewHover(null);
  onPill = false; setTimeout(() => { if (!onPill) syncRegion(); }, 200); // after the label has faded
});
// label above the hovered item: instant when moving between items, a short delay for the first one
const tip = $('tip'); let tipFor = null, tipTimer = 0;
function showTip(el) {
  if (el === tipFor) return; tipFor = el; clearTimeout(tipTimer);
  if (!el) { tip.classList.remove('on'); return; }
  const place = () => {
    tip.textContent = el.dataset.tip;
    const wr = wrap.getBoundingClientRect(), r = el.getBoundingClientRect();
    tip.style.left = `${Math.max(0, Math.min(wr.width - tip.offsetWidth, r.left - wr.left + r.width / 2 - tip.offsetWidth / 2))}px`;
    tip.classList.add('on');
  };
  if (tip.classList.contains('on')) place(); else tipTimer = setTimeout(place, 260);
}

// ---------- start + apps (pinned first, then the other open ones; the agent lists them like Alt+Tab) ----------
$('start').onclick = () => send('startmenu');
let appsMsg = { pins: [], run: [] }, appsSig = '';
const attn = new Set(); // apps that flashed for attention, until you look at them
const appIcons = new Map(), cycle = new Map();
function renderApps(m) {
  if (m) appsMsg = m;
  const { pins, run } = appsMsg, byKey = new Map(run.map((r) => [r.k, r]));
  const items = pins.map((p, i) => ({ k: p.k, n: p.n, pin: i, r: byKey.get(p.k) }))
    .concat(run.filter((r) => !pins.some((p) => p.k === r.k)).map((r) => ({ k: r.k, n: r.n, pin: -1, r })));
  for (const it of items) if (it.r?.a || !it.r) attn.delete(it.k); // looked at it / closed it
  const sig = JSON.stringify(items.map((it) => [it.k, it.n, it.r?.w.length || 0, !!it.r?.a, appIcons.has(it.k), attn.has(it.k)]));
  if (sig === appsSig) return;
  appsSig = sig;
  $('apps').innerHTML = items.map((it) => `<button type="button" class="app mag${it.r ? ' run' : ''}${it.r?.a ? ' act' : ''}${attn.has(it.k) ? ' attn' : ''}" data-k="${escapeHtml(it.k)}" data-pin="${it.pin}"
    data-tip="${escapeHtml(it.n + (it.r?.w.length > 1 ? ` · ${it.r.w.length} janelas` : ''))}" aria-label="${escapeHtml(it.n)}">${appIcons.has(it.k)
      ? `<img src="${appIcons.get(it.k)}" alt="">` : `<span class="ph">${escapeHtml((it.n || '?')[0])}</span>`}<i class="dot"></i></button>`).join('');
  measureMag(); if (shown) fit();
}
$('apps').addEventListener('click', (e) => {
  if (reoDragged) { reoDragged = false; return; } // the end of a reorder drag is not a click
  const b = e.target.closest('.app'); if (!b) return;
  send('preview -');
  // like the Windows taskbar: Shift+click = a new window, Ctrl+Shift+click = a new window as administrator
  if (e.shiftKey) { send(`${e.ctrlKey ? 'runas' : 'open'} ${b.dataset.k}`); b.classList.add('launching'); setTimeout(() => b.classList.remove('launching'), 1100); return; }
  const r = appsMsg.run.find((x) => x.k === b.dataset.k);
  if (r?.w.length) { // open: bring it front (front already = minimize); several windows: each click goes to the next one
    const i = r.a && r.w.length > 1 ? ((cycle.get(r.k) ?? 0) + 1) % r.w.length : 0;
    cycle.set(r.k, i); send(`activate ${r.w[i][0]}`);
  } else if (b.dataset.pin >= 0) {
    send(`launch ${b.dataset.pin}`);
    b.classList.add('launching'); setTimeout(() => b.classList.remove('launching'), 1100);
  }
});

// live previews: resting ~0.5 s on an open app asks the agent for DWM thumbnails of its windows, right above the icon
let pvFor = null, pvTimer = 0;
function previewHover(el) {
  if (el === pvFor) return; pvFor = el; clearTimeout(pvTimer);
  const r = el && appsMsg.run.find((x) => x.k === el.dataset.k);
  if (!r || !r.w.length || reo) { send('preview -'); return; }
  pvTimer = setTimeout(() => {
    if (pvFor !== el || !lastPlace) return;
    const rc = el.getBoundingClientRect(), top = pill.getBoundingClientRect().top;
    showTip(null); tipFor = el; // the label would sit under the previews
    send(`preview ${el.dataset.k} ${Math.round(lastPlace.x + (rc.left + rc.width / 2) * lastSf)} ${Math.round(lastPlace.y + top * lastSf)}`);
  }, 550);
}

// drag a pinned icon sideways to reorder (saved by the agent); a press without movement stays a click
let reo = null, reoDragged = false;
$('apps').addEventListener('pointerdown', (e) => {
  const b = e.target.closest('.app'); if (!b || e.button !== 0 || !(+b.dataset.pin >= 0)) return;
  const els = [...$('apps').children].filter((x) => +x.dataset.pin >= 0);
  reo = { b, x0: e.clientX, id: e.pointerId, els, from: els.indexOf(b), to: els.indexOf(b), slot: b.offsetWidth + 2 }; reoDragged = false;
});
$('apps').addEventListener('pointermove', (e) => {
  if (!reo) return; const dx = e.clientX - reo.x0;
  if (!reoDragged && Math.abs(dx) < 6) return;
  if (!reoDragged) { reoDragged = true; reo.b.setPointerCapture(reo.id); reo.b.classList.add('dragging'); showTip(null); send('preview -'); }
  reo.b.style.translate = `${dx}px 0`;
  const to = Math.max(0, Math.min(reo.els.length - 1, reo.from + Math.round(dx / reo.slot))); reo.to = to;
  reo.els.forEach((el, i) => {
    if (el === reo.b) return;
    const s = reo.from < to ? (i > reo.from && i <= to ? -reo.slot : 0) : (i >= to && i < reo.from ? reo.slot : 0);
    el.style.translate = s ? `${s}px 0` : '';
  });
});
const endReorder = () => {
  if (!reo) return; const r = reo; reo = null;
  r.els.forEach((el) => { el.style.translate = ''; }); r.b.classList.remove('dragging');
  if (!reoDragged || r.to === r.from) return;
  const order = r.els.map((el) => +el.dataset.pin); const [moved] = order.splice(r.from, 1); order.splice(r.to, 0, moved);
  send(`order ${order.join(',')}`);
  appsMsg = { ...appsMsg, pins: order.map((i) => appsMsg.pins[i]) }; appsSig = ''; renderApps(); // optimistic; the agent confirms
};
$('apps').addEventListener('pointerup', endReorder); $('apps').addEventListener('pointercancel', endReorder);

// the wheel over an app with several windows steps through them (one step per notch, at most every 180 ms)
let wheelAt = 0;
$('apps').addEventListener('wheel', (e) => {
  const b = e.target.closest('.app'); const r = b && appsMsg.run.find((x) => x.k === b.dataset.k);
  if (!r || r.w.length < 2) return;
  e.preventDefault(); if (Date.now() - wheelAt < 180) return; wheelAt = Date.now();
  const i = (((cycle.get(r.k) ?? 0) + (e.deltaY > 0 ? 1 : -1)) % r.w.length + r.w.length) % r.w.length;
  cycle.set(r.k, i); send('preview -'); send(`focus ${r.w[i][0]}`);
}, { passive: false });

// Recycle Bin: click opens it, right click empties it (Windows asks first), files dropped on it go there (see onDragDropEvent)
$('trash').onclick = () => send('trashopen');
$('trash').oncontextmenu = (e) => { e.preventDefault(); e.stopPropagation(); send('trashempty'); };
function onTrash(full) { $('trash').classList.toggle('full', full); $('trash').dataset.tip = full ? 'Lixeira · botão direito esvazia' : 'Lixeira (vazia)'; }

// middle click: a new window of that app
$('apps').addEventListener('auxclick', (e) => {
  const b = e.target.closest('.app'); if (!b || e.button !== 1) return;
  e.preventDefault(); send(`open ${b.dataset.k}`);
  b.classList.add('launching'); setTimeout(() => b.classList.remove('launching'), 1100);
});
// the taskbar's attention flash: the agent's shell hook names the window; mark its app until it is looked at
function onAttn(h) {
  const r = appsMsg.run.find((x) => x.w.some((w) => w[0] === h));
  if (r && !r.a && !attn.has(r.k)) { attn.add(r.k); appsSig = ''; renderApps(); }
}
// right-click menu: the app's own tasks from its jump list (Opera: new private window…), new window, close, pin
let ctxKey = null;
document.addEventListener('contextmenu', (e) => e.preventDefault()); // never the browser's own menu
$('apps').addEventListener('contextmenu', (e) => {
  const b = e.target.closest('.app'); if (!b) return;
  ctxKey = b.dataset.k; setSysOpen(false); setSndOpen(false); showTip(null);
  send(`menu ${ctxKey}`);
});
function onMenu(m) {
  if (m.k !== ctxKey) return;
  const btn = (attrs, label, cls = '') => `<button type="button" role="menuitem" class="${cls}" ${attrs}>${escapeHtml(label)}</button>`;
  $('ctx').innerHTML = m.tasks.map((t) => btn(`data-jl="${escapeHtml(t.id)}"`, t.t)).join('') + (m.tasks.length ? '<hr>' : '')
    + (m.tasks.some((t) => /^nova janela$/i.test(t.t)) ? '' : btn('data-act="open"', 'Nova janela')) // the app's own one wins
    + (m.wins ? btn('data-act="close"', m.wins > 1 ? `Fechar ${m.wins} janelas` : 'Fechar janela') : '')
    + (m.pinned ? btn('data-act="unpin"', 'Desafixar do dock', 'muted') : m.canPin ? btn('data-act="pin"', 'Fixar no dock', 'muted') : '');
  const b = [...$('apps').children].find((x) => x.dataset.k === ctxKey); if (!b) return;
  const wr = wrap.getBoundingClientRect(), r = b.getBoundingClientRect(), menu = $('ctx');
  wrap.classList.add('ctx-open-measure');
  menu.style.left = `${Math.max(0, Math.min(wr.width - menu.offsetWidth, r.left - wr.left + r.width / 2 - menu.offsetWidth / 2))}px`;
  wrap.classList.remove('ctx-open-measure');
  setPanel('ctx-open', true);
}
$('ctx').addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b || !ctxKey) return;
  send(b.dataset.jl ? `jl ${b.dataset.jl}` : `${b.dataset.act} ${ctxKey}`);
  setPanel('ctx-open', false);
});
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') setPanel('ctx-open', false); });
document.body.addEventListener('mouseleave', () => setTimeout(() => { if (!hovering) setPanel('ctx-open', false); }, 500));
pill.addEventListener('click', (e) => { if (!e.target.closest('.ctx')) setPanel('ctx-open', false); });
$('desk').onclick = () => send('showdesktop');

// ---------- now playing ----------
let mediaCtl = null;
function renderMedia(m) {
  mediaCtl = m; const s = m?.currentSession, on = !!s?.title;
  if ($('media').hidden === on) { $('media').hidden = !on; measureMag(); if (shown) fit(); }
  if (!on) return;
  $('m-art').dataset.tip = s.artist ? `${s.title} — ${s.artist}` : s.title;
  const art = lastArt && lastArt.key === `${s.title}|${s.artist || ''}` && lastArt.data;
  $('m-art').style.backgroundImage = art ? `url("${art}")` : '';
  $('m-art').innerHTML = art ? '' : ICON.music;
  const icon = s.isPlaying ? ICON.pause : ICON.play;
  if ($('m-pp').dataset.sig !== icon) { $('m-pp').dataset.sig = icon; $('m-pp').innerHTML = icon; }
  $('m-pp').dataset.tip = s.isPlaying ? 'Pausar' : 'Tocar';
}
$('m-pp').onclick = () => mediaCtl?.togglePlayPause().catch?.(console.warn);
$('m-art').onclick = () => send('mediaapp'); // the app that is playing comes to the front

// ---------- clock / network / volume / tray icons ----------
function renderClock() {
  const d = new Date();
  $('time').textContent = d.toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
  $('date').textContent = d.toLocaleDateString('pt-BR');
}
setInterval(() => shown && renderClock(), 10_000);

function renderNet(n) {
  const i = n?.defaultInterface, g = n?.defaultGateway;
  let icon = NET.off, tip = 'Sem conexão';
  if (i?.type === 'wifi') { const s = g?.signalStrength ?? 100; icon = NET.wifi(s > 75 ? 3 : s > 50 ? 2 : s > 25 ? 1 : 0); tip = g?.ssid ? `Wi-Fi: ${g.ssid}` : 'Wi-Fi'; }
  else if (i) { icon = NET.ethernet; tip = i.friendlyName || 'Ethernet'; }
  if ($('net').dataset.sig !== icon + tip) { $('net').dataset.sig = icon + tip; $('net').innerHTML = icon; $('net').title = tip; }
}
let audio = null;
function renderVol(a) {
  audio = a; const d = a?.defaultPlaybackDevice;
  const icon = volIcon(d?.volume ?? 0, d?.isMuted);
  if ($('vol').dataset.sig !== icon) { $('vol').dataset.sig = icon; $('vol').innerHTML = icon; }
  $('vol').title = d ? `${outName(d.name)}: ${d.isMuted ? 'mudo' : d.volume + '%'} · clique para som e saída` : 'Som';
  if (wrap.classList.contains('snd-open')) renderSnd();
}
// Sound panel (speaker button): volume + where the sound goes, one click from headset to monitor — instead of Windows'
// Quick Settings, and reachable over games (user, 2026-11-30).
let sndSig = '', sndDrag = false, sndTimer = 0;
function renderSnd() {
  const d = audio?.defaultPlaybackDevice; if (!d) return;
  const v = d.isMuted ? 0 : Math.round(d.volume), r = $('snd-range');
  if (!sndDrag) { r.value = v; r.style.setProperty('--v', `${v}%`); $('snd-val').textContent = v; }
  const icon = volIcon(v, d.isMuted); if ($('snd-ic').dataset.sig !== icon) { $('snd-ic').dataset.sig = icon; $('snd-ic').innerHTML = icon; }
  const list = (audio.playbackDevices || []).filter((x) => x.deviceId), cur = d.deviceId;
  const sig = list.map((x) => x.deviceId + x.name).join('|') + '#' + cur;
  if (sig === sndSig) return;
  sndSig = sig;
  $('snd-outs').innerHTML = list.length < 2 ? '' : list.map((x) => `<button type="button" data-id="${escapeHtml(x.deviceId)}" class="${x.deviceId === cur ? 'on' : ''}" title="${escapeHtml(x.name)}">${outIcon(x.name)}<span>${escapeHtml(outName(x.name))}</span><i class="ck">${ICON.check}</i></button>`).join('');
  if (shown) fit();
}
$('snd-range').addEventListener('input', (e) => {
  sndDrag = true; const v = Number(e.target.value);
  e.target.style.setProperty('--v', `${v}%`); $('snd-val').textContent = v;
  clearTimeout(sndTimer); sndTimer = setTimeout(() => audio?.setVolume(v).catch(console.warn), 40);
});
$('snd-range').addEventListener('change', () => setTimeout(() => { sndDrag = false; }, 400));
$('snd-outs').addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b || b.classList.contains('on')) return;
  for (const x of $('snd-outs').children) x.classList.toggle('on', x === b); // optimistic; the audio provider confirms
  send(`audioout ${b.dataset.id}`);
});
// Panels above the pill: grow the window first with the panel laid out but invisible, then let it spring in (the window
// used to grow AFTER it appeared, so the animation ran clipped and the panel jumped); closing animates out, then shrinks.
async function setPanel(cls, open) {
  const isOpen = wrap.classList.contains(cls) && !wrap.classList.contains(`${cls}-closing`);
  if (isOpen === open) return;
  if (open) {
    wrap.classList.remove(`${cls}-closing`, cls); wrap.classList.add(`${cls}-measure`);
    syncRegion(); // the region grows to the panel first (no resize), then it springs in
    wrap.classList.remove(`${cls}-measure`); wrap.classList.add(cls);
  } else {
    wrap.classList.add(`${cls}-closing`);
    await new Promise((r) => setTimeout(r, perf ? 0 : 180));
    if (!wrap.classList.contains(`${cls}-closing`)) return; // reopened meanwhile
    wrap.classList.remove(cls, `${cls}-closing`);
    syncRegion();
  }
}
function setSndOpen(open) {
  if (open) { setSysOpen(false); renderSnd(); }
  $('vol').setAttribute('aria-expanded', String(open));
  return setPanel('snd-open', open);
}
$('vol').addEventListener('wheel', (e) => {
  const d = audio?.defaultPlaybackDevice; if (!d) return;
  e.preventDefault();
  audio.setVolume(Math.max(0, Math.min(100, Math.round(d.volume - Math.sign(e.deltaY) * 2)))).catch(console.warn);
}, { passive: false });

let systray = null, sysKey = '';
function renderSys(s) {
  systray = s;
  const icons = (s?.icons || []).filter((i) => !/^zebar\b/i.test(i.tooltip || '')); // Zebar's own icon: its menu can quit the widgets
  const key = icons.map((i) => i.id + i.iconHash + i.tooltip).join('|');
  if (key === sysKey) return; // the provider re-emits on every change; only touch the DOM when icons really changed
  sysKey = key;
  wrap.classList.toggle('no-icons', !icons.length);
  $('sys').innerHTML = icons.map((i, n) => `<button type="button" style="--i:${n}" data-id="${escapeHtml(i.id)}" title="${escapeHtml(i.tooltip || '')}"><img src="${escapeHtml(i.iconUrl)}" alt=""></button>`).join('');
  if (shown) fit();
}
$('sys').addEventListener('click', (e) => { const b = e.target.closest('button'); if (b) systray?.onLeftClick(b.dataset.id).catch(console.warn); });
$('sys').addEventListener('contextmenu', (e) => { const b = e.target.closest('button'); if (b) { e.preventDefault(); systray?.onRightClick(b.dataset.id).catch(console.warn); } });

// chevron: the background apps' icons live in a small panel above the pill
function setSysOpen(open) {
  if (open) setSndOpen(false);
  $('more').setAttribute('aria-expanded', String(open));
  return setPanel('sys-open', open);
}
const panelOpen = (cls) => wrap.classList.contains(cls) && !wrap.classList.contains(`${cls}-closing`);
$('more').onclick = () => setSysOpen(!panelOpen('sys-open'));
$('net').onclick = () => send('quick');                       // Win+A: quick settings (Wi-Fi, Bluetooth)
$('vol').onclick = () => setSndOpen(!panelOpen('snd-open'));
$('clock').onclick = () => send('notif');                    // Win+N: notifications + calendar

// brightness: the monitor itself over DDC/CI (via the agent); the wheel steps 5 %, the label shows the level live
let bright = null, brightTimer = 0, brightUserAt = 0;
$('bright').innerHTML = ICON.sun;
function onBrightness(m) {
  if ($('bright').hidden === !!m.ok) { $('bright').hidden = !m.ok; if (shown) fit(); }
  if (!m.ok || Date.now() - brightUserAt < 1500) return; // a confirmation of an older wheel step: don't jump back
  bright = m.value; brightTip();
}
function brightTip() { $('bright').dataset.tip = `Brilho ${bright}% · role para ajustar`; if (tipFor === $('bright')) tip.textContent = $('bright').dataset.tip; }
$('bright').addEventListener('wheel', (e) => {
  if (bright == null) return;
  e.preventDefault();
  bright = Math.max(0, Math.min(100, Math.round((bright - Math.sign(e.deltaY) * 5) / 5) * 5)); brightUserAt = Date.now();
  brightTip();
  clearTimeout(brightTimer); brightTimer = setTimeout(() => send(`brightness ${bright}`), 60);
}, { passive: false });

// drives: an icon while something ejectable is plugged in; click opens it in Explorer, right click ejects it
function onDriveMsg(m) {
  if (m.added && m.ejectable) drives.set(m.letter, m); else if (m.added === false) drives.delete(m.letter);
  const want = !drives.size;
  if ($('drv').hidden !== want) { $('drv').hidden = want; if (shown) fit(); }
  const d = lastDrive();
  $('drv').dataset.tip = d ? `${d.label || 'Unidade'} (${d.letter}:) · clique abre, botão direito ejeta` : 'Unidades conectadas';
}
const lastDrive = () => [...drives.values()].pop();
$('drv').onclick = () => { const d = lastDrive(); if (d) send(`opendrive ${d.letter}`); };
$('drv').oncontextmenu = (e) => { e.preventDefault(); e.stopPropagation(); const d = lastDrive(); if (d) send(`eject ${d.letter}`); };

// ---------- batteries ----------
function renderBatt() {
  const row = $('batt');
  if (!devices.length) {
    row.innerHTML = `<span class="chip sleep" title="Sem dispositivos"><span class="ring" style="--c:var(--text-3)">${ringSvg(0, 26, 2.5)}<span class="ico">${ICON.bluetooth}</span></span><b>–</b></span>`;
  } else {
    const list = [...devices].sort((a, b) => b.online - a.online); // awake devices first
    const extra = list.length > SLOTS ? list.length - (SLOTS - 1) : 0;
    row.innerHTML = list.slice(0, extra ? SLOTS - 1 : SLOTS).map((d) => `
      <span class="chip ${d.online ? '' : 'sleep'} ${d.charging ? 'charging' : ''}" title="${escapeHtml(d.name)} — ${d.level ?? '–'}%">
        <span class="ring" style="--c:${d.charging ? 'var(--green)' : color(d.level)}">${ringSvg(d.level, 26, 2.5)}<span class="ico">${d.charging ? ICON.bolt : ICON[d.kind] || ICON.device}</span></span>
        <b class="num">${d.level == null ? '–' : d.level + '%'}</b>
      </span>`).join('') + (extra ? `<span class="chip more"><b>+${extra}</b></span>` : '');
  }
  if (shown) fit();
}

const prevLevel = {};
function onBatteries(list) {
  devices = list.map((d) => {
    if (d.level != null) lastKnown[d.id] = { level: d.level, at: Date.now() };
    return { ...d, name: ALIASES[d.id] || d.name, level: d.level ?? lastKnown[d.id]?.level ?? null }; // sleeping 2.4G mouse: last reading
  });
  // a device crossing into low battery: a Windows notification (the agent limits repeats)
  for (const d of devices) if (d.online && !d.charging && d.level != null && d.level <= LOW && d.id in prevLevel && prevLevel[d.id] > LOW) send(`toast Bateria baixa: ${d.name}\t${d.level}% restantes`);
  for (const d of devices) if (d.level != null) prevLevel[d.id] = d.level;
  store.set(lastKnown);
  renderBatt();
}

function onChrome(msg) {
  if (msg.hot !== hot || msg.maxed !== maxed) { hot = msg.hot; maxed = msg.maxed; syncReveal(); }
}
// Performance mode (game / heavy app running): no transitions, nothing optional. It no longer hides the pill.
let perf = false, game = false;
function onPerf(on, isGame = false) {
  perf = on; game = on && isGame;
  document.body.classList.toggle('perf', on);
  syncReveal();
}
function onFullscreen(on) { fullscreen = on; syncReveal(); }

// ---------- boot ----------
renderClock();
const zebar = await loadZebar();
if (zebar) {
  const w = zebar.currentWidget();
  win = w.tauriWindow;
  dpi = zebar; // LogicalSize/PhysicalPosition are re-exported by the local bundle
  const [p0, s0] = await Promise.all([win.outerPosition(), win.outerSize()]);
  centerX = p0.x + s0.width / 2; bottom = p0.y + s0.height;
  await win.hide().catch(() => {});

  // a file dragged from Explorer onto an icon: that icon lights up; dropping opens the file with that app
  try {
    let lit = null;
    await win.onDragDropEvent((ev) => {
      const p = ev.payload, pos = p.position ? { x: p.position.x / devicePixelRatio, y: p.position.y / devicePixelRatio } : null;
      const b = pos && document.elementFromPoint(pos.x, pos.y)?.closest('.app');
      if (p.type === 'drop' && b?.id === 'trash' && p.paths?.length) { b.classList.remove('drop'); p.paths.slice(0, 50).forEach((f) => send(`trash ${f}`)); lit = null; return; }
      if (lit && lit !== b) lit.classList.remove('drop');
      lit = p.type === 'drop' || p.type === 'leave' ? null : b;
      if (lit) lit.classList.add('drop');
      if (p.type === 'drop' && b && p.paths?.length) { b.classList.remove('drop'); send(`dropopen ${b.dataset.k}\t${p.paths[0]}`); b.classList.add('launching'); setTimeout(() => b.classList.remove('launching'), 1100); }
    });
  } catch (e) { console.warn('drag-drop', e); }
  const providers = zebar.createProviderGroup({ systray: { type: 'systray' }, network: { type: 'network', refreshInterval: 15000 }, audio: { type: 'audio' }, media: { type: 'media' } });
  const render = () => { const o = providers.outputMap; renderSys(o.systray); renderNet(o.network); renderVol(o.audio); renderMedia(o.media); };
  render(); providers.onOutput(render);

  const dir = w.htmlPath.replace(/[\\/][^\\/]+$/, '');
  let backoff = 2000, buf = '';
  const startAgent = async () => {
    try { agent = await zebar.shellSpawn(`${dir}\\omega-battery.exe`, ['--watch']); }
    catch (e) { console.warn('agent spawn', e); agent = null; setTimeout(startAgent, backoff = Math.min(backoff * 2, 60000)); return; }
    buf = '';
    agent.onExit(() => { agent = null; setTimeout(startAgent, backoff = Math.min(backoff * 2, 60000)); });
    agent.onStdout(onAgentOutput);
    send('refresh'); // states are only sent on change: ask for all of them again in case the first lines were missed
    send('brightness ?'); // does the monitor speak DDC/CI? (shows the sun button)
  };
  const onAgentOutput = (chunk) => {
    backoff = 2000;
    buf += chunk;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, i).trim(); buf = buf.slice(i + 1);
      if (!line) continue;
      try {
        const msg = JSON.parse(line);
        if (msg.type === 'batteries') onBatteries(msg.devices);
        else if (msg.type === 'fullscreen') onFullscreen(msg.on);
        else if (msg.type === 'perf') onPerf(msg.on, msg.game);
        else if (msg.type === 'chrome') onChrome(msg);
        else if (msg.type === 'art') { lastArt = msg; renderMedia(mediaCtl); }
        else if (msg.type === 'apps') renderApps(msg);
        else if (msg.type === 'menu') onMenu(msg);
        else if (msg.type === 'attn') onAttn(msg.h);
        else if (msg.type === 'icon' && msg.k && /^data:image\/png;base64,/.test(msg.d || '')) { appIcons.set(msg.k, msg.d); renderApps(); }
        else if (msg.type === 'brightness') onBrightness(msg);
        else if (msg.type === 'drive') onDriveMsg(msg);
        else if (msg.type === 'trash') onTrash(msg.full);
      } catch (e) { console.warn('agent line', line, e); }
    }
  };
  startAgent();
} else {
  // Browser preview with mock data: demo.show() / demo.hide()
  document.body.style.background = 'radial-gradient(90% 70% at 70% 100%,#4a5466,#15171c 70%)';
  renderNet({ defaultInterface: { type: 'wifi' }, defaultGateway: { ssid: 'Casa', signalStrength: 70 } });
  const outs = [{ deviceId: '{0.0.0.00000000}.{a1}', name: 'Fones de ouvido (QCY H4)' }, { deviceId: '{0.0.0.00000000}.{b2}', name: 'LG HDR 4K (NVIDIA High Definition Audio)' }];
  renderVol({ defaultPlaybackDevice: { deviceId: outs[0].deviceId, name: 'Fones de ouvido (QCY H4)', volume: 40, isMuted: false }, playbackDevices: outs, setVolume: async () => {} });
  onBatteries([
    { id: 'bt:qcy', name: 'QCY H4', kind: 'headphones', level: 80, charging: true, online: true, source: 'bluetooth' },
    { id: '25a7:fa7b', name: '2.4G Dual Mode Mouse', kind: 'mouse', level: 100, charging: false, online: true, source: '2.4g' },
    { id: '25a7:fa7c', name: '2.4G Wireless Receiver', kind: 'mouse', level: 18, charging: false, online: false, source: '2.4g' },
  ]);
  const tile = (c, l) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" rx="15" fill="${c}"/><text x="32" y="42" font-size="28" text-anchor="middle" fill="white" font-family="Segoe UI">${l}</text></svg>`)}`;
  [['explorer', '#f5b400', 'E'], ['tv', '#111', 'tv'], ['chrome', '#1a73e8', 'C'], ['steam', '#1b2838', 'S'], ['claude', '#d97757', 'A']].forEach(([k, c, l]) => appIcons.set(k, tile(c, l)));
  renderApps({ pins: [{ k: 'explorer', n: 'Explorador de Arquivos' }, { k: 'tv', n: 'Apple TV' }, { k: 'chrome', n: 'Google Chrome' }, { k: 'steam', n: 'Steam' }],
    run: [{ k: 'chrome', n: 'Google Chrome', a: true, w: [[1, 'x'], [2, 'y']] }, { k: 'claude', n: 'Claude', a: false, w: [[3, 'z']] }] });
  renderMedia({ currentSession: { title: 'Seaside Line', artist: 'Aoi Harbor', isPlaying: true }, togglePlayPause: async () => {} });
  window.demo = { show: () => { hot = true; syncReveal(); }, hide: () => { hot = false; syncReveal(); },
    menu: () => { ctxKey = 'chrome'; onMenu({ k: 'chrome', tasks: [{ id: 'j0', t: 'Nova janela privada' }, { id: 'j1', t: 'Nova janela' }, { id: 'j2', t: 'Nova guia' }], pinned: true, wins: 2, canPin: true }); },
    attn: () => { attn.add('claude'); appsSig = ''; renderApps(); } };
}
