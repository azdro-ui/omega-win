//! A stand-in game for measuring the Turbo: a D3D11 flip-model window at a fixed frame rate, windowed or in exclusive
//! fullscreen (which Windows 10/11 runs through fullscreen optimizations, as it does real games).
//! With --sim it is a little 3D camera (90° field of view) inside a ring of stripes, turned by the simulated mouse
//! (input::sim_x) the way a shooter's camera follows the real one: the mouse is read once at the start of each frame,
//! then the frame is drawn and presented. A crosshair and a health bar sit on top, fixed, like a game's interface.
//! Right before each present it writes two times into its top-left pixels (see STAMP_BITS): row 0 = when it presented,
//! row 1 = when it read the mouse. The Turbo reads them back to measure delays exactly.
use crate::*;

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_DESTROY { unsafe { PostQuitMessage(0) }; return LRESULT(0); }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// a ring of stripes all around the camera (in 4096ths of a turn), of varied width and shade, so every direction looks different
const WORLD: i32 = 4096;
fn world() -> [Vec<(i32, i32)>; 3] {
    let mut s = 12345u64;
    let mut next = |m: u64| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((s >> 33) % m) as i32 };
    let mut shades: [Vec<(i32, i32)>; 3] = Default::default();
    let mut x = 0;
    while x < WORLD { let w = 6 + next(60); shades[next(3) as usize].push((x, w)); x += w + 4 + next(40); }
    shades
}

/// the scene's extras: walking camera, pillars and the moving object; `load` = GPU work per frame (iterations of a heavy
/// shader over a 1920×1080 target), to make the target GPU-bound like a heavy game
#[derive(Clone, Copy, Default)]
pub struct Extras { pub walk: bool, pub objects: bool, pub load: u32 }

const LOAD: &str = r#"
cbuffer C : register(b0) { float iters; float3 pad; };
float4 vs(uint id : SV_VertexID) : SV_Position { float2 uv = float2((id << 1) & 2, id & 2); return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1); }
float4 ps(float4 p : SV_Position) : SV_Target { float a = p.x * 0.001 + p.y; [loop] for (int i = 0; i < (int)iters; i++) a = sin(a) * 1.0001 + cos(a * 1.3); return a; }
"#;

pub fn run(fps: f64, fullscreen: bool, secs: f64, sim: bool, ex: Extras) -> Result<()> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = w!("OmegaTurboTestGame");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let mut r = RECT { left: 0, top: 0, right: 960, bottom: 540 };
        AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, false)?;
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Omega Turbo - alvo de teste"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            80, 80, r.right - r.left, r.bottom - r.top, None, None, inst, None)?;
        let (dev, ctx) = device()?;
        let ctx1: ID3D11DeviceContext1 = ctx.cast()?;
        let desc = DXGI_SWAP_CHAIN_DESC1 { Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default() };
        let sc = CreateDXGIFactory1::<IDXGIFactory2>()?.CreateSwapChainForHwnd(&dev, hwnd, &desc, None, None)?;
        if fullscreen { sc.SetFullscreenState(true, None)?; }
        let shades = world();
        // the GPU load: a heavy pass into a target nobody shows (the driver can't skip it)
        let load = if ex.load > 0 {
            let (v, p) = (warp::compile(LOAD, s!("vs"), s!("vs_5_0"))?, warp::compile(LOAD, s!("ps"), s!("ps_5_0"))?);
            let (mut vs, mut ps) = (None, None);
            dev.CreateVertexShader(warp::bytes(&v), None, Some(&mut vs))?;
            dev.CreatePixelShader(warp::bytes(&p), None, Some(&mut ps))?;
            let d = D3D11_TEXTURE2D_DESC { Width: 1920, Height: 1080, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
            let mut t = None; dev.CreateTexture2D(&d, None, Some(&mut t))?;
            let mut rt = None; dev.CreateRenderTargetView(&t.unwrap(), None, Some(&mut rt))?;
            let cb = warp::cbuffer(&dev, 16)?;
            // spread over 100 draws, like a real game's frame (the GPU can let others in between draws)
            ctx.UpdateSubresource(&cb, 0, None, [ex.load as f32 / 100.0, 0.0, 0.0, 0.0].as_ptr() as *const _, 0, 0);
            Some((vs.unwrap(), ps.unwrap(), rt.unwrap(), cb))
        } else { None };
        let colors = [[0.30f32, 0.34, 0.42, 1.0], [0.55, 0.60, 0.70, 1.0], [0.85, 0.88, 0.95, 1.0]];
        let (t0, period) = (now100(), (1e7 / fps) as i64);
        let mut size = (0, 0);
        let mut n: i64 = 0;
        let (mut occluded, mut fs_lost) = (0u32, 0u32);
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { return Ok(()); }
                let _ = TranslateMessage(&msg); DispatchMessageW(&msg);
            }
            if now100() - t0 > (secs * 1e7) as i64 { break; }
            let sample = now100();   // the "game" reads the mouse here, at the start of its frame
            let mut c = RECT::default(); let _ = GetClientRect(hwnd, &mut c);
            let (w, h) = (c.right, c.bottom);
            if w <= 0 || h <= 0 { std::thread::sleep(std::time::Duration::from_millis(10)); continue; }
            if (w, h) != size { sc.ResizeBuffers(0, w as u32, h as u32, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?; size = (w, h); }
            let bb: ID3D11Texture2D = sc.GetBuffer(0)?;
            let mut rtv = None; dev.CreateRenderTargetView(&bb, None, Some(&mut rtv))?;
            let rtv = rtv.unwrap();
            if let Some((vs, ps, rt, cb)) = &load {
                ctx.OMSetRenderTargets(Some(&[Some(rt.clone())]), None);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: 1920.0, Height: 1080.0, MaxDepth: 1.0, ..Default::default() }]));
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.IASetInputLayout(None);
                ctx.VSSetShader(vs, None); ctx.PSSetShader(ps, None);
                ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
                for _ in 0..100 { ctx.Draw(3, 0); }
                ctx.OMSetRenderTargets(None, None);
            }
            ctx.ClearRenderTargetView(&rtv, &[0.05, 0.06, 0.09, 1.0]);
            if sim {
                // a pinhole camera turned by the mouse: a stripe at angle a shows at x = f·tan(a − yaw)
                let yaw = input::sim_x(sample) * input::SIM_RAD;
                let f = w as f64 / 2.0 / (input::SIM_FOV / 2.0).tan();
                let tau = std::f64::consts::TAU;
                let screen = |a: f64| -> Option<f64> {
                    let d = (a - yaw + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI;
                    (d.abs() < 1.45).then(|| w as f64 / 2.0 + f * d.tan())
                };
                for (shade, list) in shades.iter().enumerate() {
                    let rects: Vec<RECT> = list.iter().filter_map(|&(x, sw)| {
                        let (a0, a1) = (x as f64 / WORLD as f64 * tau, (x + sw) as f64 / WORLD as f64 * tau);
                        let (l, r) = (screen(a0)?, screen(a1)?);
                        (r > l && r > 0.0 && l < w as f64).then(|| RECT { left: l.max(0.0) as i32, top: 0, right: r.min(w as f64) as i32, bottom: h })
                    }).collect();
                    if !rects.is_empty() { ctx1.ClearView(&rtv, &colors[shade], Some(&rects)); }
                }
                // pillars at different depths (far first, so the near ones cover them) and the moving orange object
                if ex.objects {
                    let mut things: Vec<(f64, f64, f64, [f32; 4])> = input::pillars().into_iter().map(|(x, z, hw)| (x, z, hw, [0.62, 0.42, 0.30, 1.0])).collect();
                    things.push((input::sim_obj_x(sample), input::OBJ_Z, 0.13, [1.0, 0.55, 0.08, 1.0]));
                    let mut drawn: Vec<(f64, RECT, [f32; 4])> = things.iter().filter_map(|&(x, z, hw, col)| {
                        let (sx, zc) = input::sim_project(sample, x, z, w as f64, f, ex.walk)?;
                        let (half, tall) = (f * hw / zc, f * 0.8 / zc);
                        let r = RECT { left: (sx - half).max(0.0) as i32, top: (h as f64 / 2.0 - tall).max(0.0) as i32, right: (sx + half).min(w as f64) as i32, bottom: (h as f64 / 2.0 + tall).min(h as f64) as i32 };
                        (r.right > r.left && r.bottom > r.top).then_some((zc, r, col))
                    }).collect();
                    drawn.sort_by(|a, b| b.0.total_cmp(&a.0));
                    for (_, r, col) in drawn { ctx1.ClearView(&rtv, &col, Some(&[r])); }
                }
                // the interface: a magenta crosshair (the Turbo checks it stays put) and a green health bar
                let (cx, cy) = (w / 2, h / 2);
                ctx1.ClearView(&rtv, &[1.0, 0.0, 1.0, 1.0], Some(&[RECT { left: cx - 10, top: cy - 1, right: cx + 10, bottom: cy + 1 }, RECT { left: cx - 1, top: cy - 10, right: cx + 1, bottom: cy + 10 }]));
                ctx1.ClearView(&rtv, &[0.1, 0.8, 0.3, 1.0], Some(&[RECT { left: 24, top: h - 48, right: 224, bottom: h - 24 }]));
            } else {
                // a bar crossing the screen every 2 s, over stripes
                let stripes: Vec<RECT> = (0..w / 80).map(|i| RECT { left: i * 80, top: 0, right: i * 80 + 2, bottom: h }).collect();
                ctx1.ClearView(&rtv, &[0.16, 0.18, 0.24, 1.0], Some(&stripes));
                let x = ((now100() - t0) as f64 / 2e7 * w as f64) as i32 % w;
                ctx1.ClearView(&rtv, &[0.22, 0.52, 0.99, 1.0], Some(&[RECT { left: x, top: 0, right: x + 24, bottom: h }]));
            }
            // the stamps: a black strip, then a white block per set bit, written as late as possible before Present
            let sw = STAMP_BITS * STAMP_PX;
            ctx1.ClearView(&rtv, &[0.0, 0.0, 0.0, 1.0], Some(&[RECT { left: 0, top: 0, right: sw, bottom: 2 * STAMP_PX }]));
            let t = now100();
            let mut bits = vec![];
            for (row, v) in [t, sample].into_iter().enumerate() {
                let y = row as i32 * STAMP_PX;
                bits.extend((0..STAMP_BITS).filter(|i| (v >> (STAMP_BITS - 1 - i)) & 1 == 1)
                    .map(|i| RECT { left: i * STAMP_PX, top: y, right: (i + 1) * STAMP_PX, bottom: y + STAMP_PX }));
            }
            ctx1.ClearView(&rtv, &[1.0, 1.0, 1.0, 1.0], Some(&bits));
            let hr = sc.Present(0, DXGI_PRESENT(0));
            hr.ok()?;
            if hr == DXGI_STATUS_OCCLUDED { occluded += 1; }
            if fullscreen {
                let mut on = BOOL(0);
                let _ = sc.GetFullscreenState(Some(&mut on), None);
                if !on.as_bool() { fs_lost += 1; }
            }
            // hold the frame rate like a capped game
            n += 1;
            let next = t0 + n * period;
            let left = next - now100();
            if left > 15_000 { std::thread::sleep(std::time::Duration::from_micros(((left - 10_000) / 10) as u64)); }
            while now100() < next { std::hint::spin_loop(); }
        }
        println!("alvo de teste: {n} quadros apresentados · tapado (occluded): {occluded}{}", if fullscreen { format!(" · fora da tela cheia: {fs_lost}") } else { String::new() });
        if fullscreen { let _ = sc.SetFullscreenState(false, None); }
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}
