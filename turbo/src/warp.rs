//! The GPU side of the Turbo.
//! - draw: the last real frame turned to where the camera is now. A camera turn is a rotation of every viewing ray, so
//!   each output pixel looks up where that ray was in the real frame (exact for turns, whatever the depth of the scene).
//!   Pixels of the game's interface (HUD mask) stay where they are; where the turn would pull the interface into the
//!   picture, the lookup steps past it; edges the turn reveals are filled with a blur of the nearest border.
//!   When the game runs in a window smaller than the screen (to render fewer pixels), the same pass upscales it to the
//!   whole monitor: a Catmull-Rom filter plus a sharpening that backs off on strong edges (so no halos), in the spirit
//!   of FSR 1; the turn and the HUD mask work in the game's own pixels.
//! - learn: the HUD mask. Each pixel keeps a score of how often it stayed the same while the camera was turning; the
//!   crosshair, health and ammo stay, the world doesn't. (Flat areas like a clear sky also score high, which is harmless:
//!   moving them or not looks the same.)
use windows::{core::*, Win32::{Foundation::*, Graphics::{Direct3D::*, Direct3D11::*}, System::LibraryLoader::*}};

const DRAW: &str = r#"
Texture2D src : register(t0); Texture2D<float> mask : register(t1); Texture2D<float> lockg : register(t2); Texture2D<float2> flow : register(t3);
Texture2D pano : register(t4); Texture2D small : register(t5);
SamplerState smp : register(s0); SamplerState wrp : register(s1);
cbuffer C : register(b0) { float2 delta; float f; float use_hud; float2 size; float flat; float scale; float2 off; float sharp; float tau;
    float flow_on; float pano_on; float2 fori; float stamp; float3 pad; };
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) { V o; o.uv = float2((id << 1) & 2, id & 2); o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1); return o; }
// the interface: the learnt mask (pixels that stay put while the camera turns) and, faster, the blocks the last real
// frames saw locked on screen (a menu panel over part of the picture)
float hud(float2 p) {
    int2 i = int2(p);
    float m = mask.Load(int3(i, 0));
    m = max(m, mask.Load(int3(i + int2(2, 0), 0))); m = max(m, mask.Load(int3(i - int2(2, 0), 0)));
    m = max(m, mask.Load(int3(i + int2(0, 2), 0))); m = max(m, mask.Load(int3(i - int2(0, 2), 0)));
    return max(m, lockg.SampleLevel(smp, p / size, 0));
}
// the ray the camera sees now at p, in the real frame's camera (yaw about the vertical, then pitch)
float3 ray(float2 p) {
    float3 d = float3(p - size * 0.5, f);
    float cy = cos(delta.x), sy = sin(delta.x);
    d = float3(d.x * cy + d.z * sy, d.y, -d.x * sy + d.z * cy);
    float cp = cos(delta.y), sp = sin(delta.y);
    return float3(d.x, d.y * cp + d.z * sp, -d.y * sp + d.z * cp);
}
// where the real frame showed what the camera sees now at p
float2 source(float2 p) {
    if (flat > 0.5) return p + f * delta;
    float3 d = ray(p);
    if (d.z <= 1e-3) return float2(-1e6, -1e6);
    return size * 0.5 + f * d.xy / d.z;
}
// what the turn reveals beyond the real frame's edge: the panorama of what was seen there before, else a blur
float4 beyond(float2 p, float2 q) {
    if (pano_on > 0.5) {
        float3 d = ray(p);
        float az = atan2(d.x, d.z) + fori.x, el = atan2(d.y, length(d.xz)) + fori.y;
        // the colour blended, the age stamp from the nearest texel (written in the last 12 real frames, else what moved
        // since shows as a stale copy; stamps run 1..255)
        float2 uv = float2(frac(az / 6.2831853), saturate(el / 2.1 + 0.5));
        float4 c = pano.SampleLevel(wrp, uv, 0);
        float a = pano.Load(int3(min(int2(uv * float2(2048, 512)), int2(2047, 511)), 0)).a;
        float age = fmod(stamp - round(a * 255.0) + 255.0, 255.0);
        if (a > 0.0 && age < 12.0) return float4(c.rgb, 1);
    }
    return small.SampleLevel(smp, saturate(q / size), 0);
}
// Catmull-Rom at q (source pixels) in 9 bilinear taps
float4 cr(float2 q) {
    float2 t = q - 0.5, f1 = floor(t), fr = t - f1;
    float2 w0 = fr * (-0.5 + fr * (1.0 - 0.5 * fr)), w1 = 1.0 + fr * fr * (-2.5 + 1.5 * fr);
    float2 w2 = fr * (0.5 + fr * (2.0 - 1.5 * fr)), w3 = fr * fr * (-0.5 + 0.5 * fr);
    float2 w12 = w1 + w2, o12 = w2 / w12;
    float2 t0 = (f1 - 0.5) / size, t3 = (f1 + 2.5) / size, t12 = (f1 + 0.5 + o12) / size;
    float4 r = src.SampleLevel(smp, float2(t0.x, t0.y), 0) * w0.x * w0.y + src.SampleLevel(smp, float2(t12.x, t0.y), 0) * w12.x * w0.y
             + src.SampleLevel(smp, float2(t3.x, t0.y), 0) * w3.x * w0.y + src.SampleLevel(smp, float2(t0.x, t12.y), 0) * w0.x * w12.y
             + src.SampleLevel(smp, float2(t12.x, t12.y), 0) * w12.x * w12.y + src.SampleLevel(smp, float2(t3.x, t12.y), 0) * w3.x * w12.y
             + src.SampleLevel(smp, float2(t0.x, t3.y), 0) * w0.x * w3.y + src.SampleLevel(smp, float2(t12.x, t3.y), 0) * w12.x * w3.y
             + src.SampleLevel(smp, float2(t3.x, t3.y), 0) * w3.x * w3.y;
    return r;
}
// the picture at q: plain when not upscaling; upscaled and sharpened (less where the detail is already strong) when it is
float4 pick(float2 q) {
    if (scale < 1.01) return src.SampleLevel(smp, q / size, 0);
    float4 c = cr(q);
    float2 e = 0.75 / size;   // a soft copy from four bilinear taps (no mipmaps needed)
    float4 blur = 0.25 * (src.SampleLevel(smp, q / size + e, 0) + src.SampleLevel(smp, q / size - e, 0) + src.SampleLevel(smp, q / size + float2(e.x, -e.y), 0) + src.SampleLevel(smp, q / size + float2(-e.x, e.y), 0));
    float4 d = c - blur;
    c += d * sharp * saturate(1.0 - 4.0 * max(abs(d.r), max(abs(d.g), abs(d.b))));
    return saturate(c);
}
float4 ps(V i) : SV_Target {
    float2 p = (i.pos.xy - off) / scale;   // this screen pixel, in the game's own pixels
    if (p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y) return float4(0, 0, 0, 1);   // bars around another aspect ratio
    if (use_hud > 0.5 && hud(p) > 0.7) return pick(p);
    float2 q = source(p);
    // what moved on its own between the last real frames (objects, the parallax of walking) keeps moving, for the
    // time since this real frame arrived (at most one real frame's time)
    if (flow_on > 0.5) q -= flow.SampleLevel(smp, saturate(q / size), 0) * tau;
    if (use_hud > 0.5) {
        float2 dir = q - p; float l = length(dir); dir = l > 0.01 ? dir / l : float2(1, 0);
        [loop] for (int k = 0; k < 16 && hud(q) > 0.7; k++) q += dir * 3;
    }
    // past the real frame's edge (with the panorama, its outer 3 px too: a window's border and rounded corners)
    float e = pano_on > 0.5 ? 3.0 : 0.0;
    if (q.x < e || q.y < e || q.x > size.x - e || q.y > size.y - e) return beyond(p, q);
    return pick(q);
}
"#;

/// the small copy of each real frame (motion.rs measures movement on it; the shader blurs revealed edges from it)
const SMALL: &str = r#"
Texture2D src : register(t0); RWTexture2D<float4> small : register(u0);
cbuffer S : register(b0) { float2 size; float2 ssize; };
[numthreads(8, 8, 1)] void cs(uint3 id : SV_DispatchThreadID) {
    if (id.x >= (uint)ssize.x || id.y >= (uint)ssize.y) return;
    float2 step = size / ssize, o = float2(id.xy) * step;
    float4 acc = 0;
    [unroll] for (int j = 0; j < 4; j++) [unroll] for (int i = 0; i < 4; i++) acc += src.Load(int3(o + (float2(i, j) + 0.5) * step / 4, 0));
    small[id.xy] = acc / 16;
}
"#;

/// the panorama: each real frame is written where the camera pointed (yaw 0..360°, pitch ±60°), so what a turn reveals
/// past the frame's edge was really seen there a moment ago
pub const PANO_W: u32 = 2048;
pub const PANO_H: u32 = 512;
const PANO: &str = r#"
Texture2D src : register(t0); Texture2D<float> mask : register(t1); RWTexture2D<float4> pano : register(u0); SamplerState smp : register(s0);
cbuffer P : register(b0) { float2 fori; float f; float x0; float2 size; float stamp; float pad; };
[numthreads(8, 8, 1)] void cs(uint3 id : SV_DispatchThreadID) {
    if (id.y >= 512) return;
    uint2 t = uint2((uint(x0) + id.x) % 2048, id.y);
    float az = t.x / 2048.0 * 6.2831853 - fori.x, el = (t.y / 512.0 - 0.5) * 2.1 - fori.y;
    az -= 6.2831853 * round(az / 6.2831853);
    float3 d = float3(sin(az) * cos(el), sin(el), cos(az) * cos(el));
    if (d.z <= 0.05) return;
    float2 q = size * 0.5 + f * d.xy / d.z;
    // not the frame's outer few px (a window's rounded corners and border), nor the interface (it stays on screen; in the
    // panorama it would show again where the turn reveals)
    if (q.x < 8 || q.y < 8 || q.x > size.x - 8 || q.y > size.y - 8) return;
    if (mask.Load(int3(int2(q), 0)) > 0.5) return;
    pano[t] = float4(src.SampleLevel(smp, q / size, 0).rgb, stamp / 255.0);
}
"#;


const LEARN: &str = r#"
Texture2D<float4> cur : register(t0); Texture2D<float4> prev : register(t1); RWTexture2D<float> score : register(u0);
cbuffer C : register(b0) { float rate; float3 pad; };
[numthreads(8, 8, 1)] void cs(uint3 id : SV_DispatchThreadID) {
    float3 d = abs(cur[id.xy].rgb - prev[id.xy].rgb);
    score[id.xy] = lerp(score[id.xy], max(d.r, max(d.g, d.b)) < 0.025 ? 1.0 : 0.0, rate);
}
"#;

type Compile = unsafe extern "system" fn(*const u8, usize, PCSTR, *const u8, *const u8, PCSTR, PCSTR, u32, u32, *mut *mut core::ffi::c_void, *mut *mut core::ffi::c_void) -> HRESULT;

/// d3dcompiler_47 ships with Windows; loaded at run time (the GNU toolchain has no import library for it)
pub fn compile(src: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    unsafe {
        let lib = LoadLibraryW(w!("d3dcompiler_47.dll"))?;
        let f: Compile = std::mem::transmute(GetProcAddress(lib, s!("D3DCompile")).ok_or_else(|| Error::new(E_FAIL, "D3DCompile ausente"))?);
        let (mut code, mut err) = (std::ptr::null_mut(), std::ptr::null_mut());
        let hr = f(src.as_ptr(), src.len(), PCSTR::null(), std::ptr::null(), std::ptr::null(), entry, target, 0, 0, &mut code, &mut err);
        if hr.is_err() {
            let msg = if err.is_null() { String::new() } else {
                let e = ID3DBlob::from_raw(err);
                String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer() as *const u8, e.GetBufferSize())).into_owned()
            };
            return Err(Error::new(hr, msg));
        }
        Ok(ID3DBlob::from_raw(code))
    }
}
pub fn bytes(b: &ID3DBlob) -> &[u8] { unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) } }
pub fn cbuffer(dev: &ID3D11Device, bytes: u32) -> Result<ID3D11Buffer> {
    let mut cb = None;
    unsafe { dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: bytes, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))? };
    Ok(cb.unwrap())
}

/// how the camera moved since the real frame, and how to draw it
#[derive(Clone, Copy)]
pub struct View { pub yaw: f32, pub pitch: f32, pub f: f32, pub hud: bool, pub flat: bool,
    /// seconds of the left-over motion to add (0 = none), and the real frame's camera (absolute yaw, pitch) for the panorama
    pub tau: f32, pub flow: bool, pub pano: bool, pub fori: (f32, f32), pub stamp: u8 }
/// where the game's picture goes on the layer: `scale` screen pixels per game pixel, from `off`; `sharp` 0..1
#[derive(Clone, Copy)]
pub struct Fitting { pub out: (i32, i32), pub scale: f32, pub off: (f32, f32), pub sharp: f32 }
impl Fitting {
    /// the game's picture as is (the layer covers the game's window)
    pub fn same(size: (i32, i32)) -> Fitting { Fitting { out: size, scale: 1.0, off: (0.0, 0.0), sharp: 0.0 } }
    /// the game's picture as large as fits on `out`, centred (bars on the sides if the shapes differ)
    pub fn upscale(size: (i32, i32), out: (i32, i32), sharp: f32) -> Fitting {
        let scale = (out.0 as f32 / size.0 as f32).min(out.1 as f32 / size.1 as f32);
        Fitting { out, scale, off: ((out.0 as f32 - size.0 as f32 * scale) / 2.0, (out.1 as f32 - size.1 as f32 * scale) / 2.0), sharp }
    }
}

pub struct Warp { vs: ID3D11VertexShader, ps: ID3D11PixelShader, smp: ID3D11SamplerState, wrp: ID3D11SamplerState, cb: ID3D11Buffer }

impl Warp {
    pub fn new(dev: &ID3D11Device) -> Result<Self> {
        unsafe {
            let (v, p) = (compile(DRAW, s!("vs"), s!("vs_5_0"))?, compile(DRAW, s!("ps"), s!("ps_5_0"))?);
            let (mut vs, mut ps, mut smp, mut wrp) = (None, None, None, None);
            dev.CreateVertexShader(bytes(&v), None, Some(&mut vs))?;
            dev.CreatePixelShader(bytes(&p), None, Some(&mut ps))?;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut smp))?;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_WRAP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut wrp))?;
            Ok(Warp { vs: vs.unwrap(), ps: ps.unwrap(), smp: smp.unwrap(), wrp: wrp.unwrap(), cb: cbuffer(dev, 80)? })
        }
    }
    pub fn draw(&self, ctx: &ID3D11DeviceContext, rtv: &ID3D11RenderTargetView, fr: &Frames, size: (i32, i32), v: View, fit: Fitting) {
        unsafe {
            let c = [v.yaw, v.pitch, v.f, v.hud as i32 as f32, size.0 as f32, size.1 as f32, v.flat as i32 as f32, fit.scale, fit.off.0, fit.off.1, fit.sharp, v.tau,
                v.flow as i32 as f32, v.pano as i32 as f32, v.fori.0, v.fori.1, v.stamp as f32, 0.0, 0.0, 0.0];
            ctx.UpdateSubresource(&self.cb, 0, None, c.as_ptr() as *const _, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: fit.out.0 as f32, Height: fit.out.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(fr.cur_srv.clone()), Some(fr.score_srv.clone()), Some(fr.lock_srv.clone()), Some(fr.flow_srv.clone()), Some(fr.pano_srv.clone()), Some(fr.small_srv.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.smp.clone()), Some(self.wrp.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None, None, None, None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

/// The per-size textures: the newest real frame, the previous one, the HUD score; its small copy, the locked blocks and
/// the left-over motion per block (motion.rs), and the panorama.
pub struct Frames {
    pub cur: ID3D11Texture2D, pub cur_srv: ID3D11ShaderResourceView,
    pub prev: ID3D11Texture2D, prev_srv: ID3D11ShaderResourceView,
    pub score_srv: ID3D11ShaderResourceView, score_uav: ID3D11UnorderedAccessView,
    pub small: ID3D11Texture2D, small_srv: ID3D11ShaderResourceView, small_uav: ID3D11UnorderedAccessView, pub ssize: (u32, u32),
    pub lock: ID3D11Texture2D, lock_srv: ID3D11ShaderResourceView, pub flow: ID3D11Texture2D, flow_srv: ID3D11ShaderResourceView, pub grid: (u32, u32),
    pano_srv: ID3D11ShaderResourceView, pano_uav: ID3D11UnorderedAccessView,
    small_cs: ID3D11ComputeShader, pano_cs: ID3D11ComputeShader, cb: ID3D11Buffer, smp: ID3D11SamplerState,
}
impl Frames {
    pub fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, w: i32, h: i32) -> Result<Self> {
        unsafe {
            use windows::Win32::Graphics::Dxgi::Common::*;
            let tex = |tw: u32, th: u32, fmt, bind: i32| -> Result<ID3D11Texture2D> {
                let d = D3D11_TEXTURE2D_DESC { Width: tw, Height: th, MipLevels: 1, ArraySize: 1, Format: fmt, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT, BindFlags: bind as u32, ..Default::default() };
                let mut t = None; dev.CreateTexture2D(&d, None, Some(&mut t))?; Ok(t.unwrap())
            };
            let srv = |t: &ID3D11Texture2D| -> Result<ID3D11ShaderResourceView> { let mut v = None; dev.CreateShaderResourceView(t, None, Some(&mut v))?; Ok(v.unwrap()) };
            let uav = |t: &ID3D11Texture2D| -> Result<ID3D11UnorderedAccessView> { let mut v = None; dev.CreateUnorderedAccessView(t, None, Some(&mut v))?; Ok(v.unwrap()) };
            let (w, h) = (w as u32, h as u32);
            let srb = D3D11_BIND_SHADER_RESOURCE.0;
            let cur = tex(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, srb)?;
            let prev = tex(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, srb)?;
            let score = tex(w, h, DXGI_FORMAT_R32_FLOAT, srb | D3D11_BIND_UNORDERED_ACCESS.0)?;
            let score_uav = uav(&score)?;
            ctx.ClearUnorderedAccessViewFloat(&score_uav, &[0.0; 4]);
            let ssize = (crate::motion::SW as u32, ((crate::motion::SW as u32 * h) / w.max(1)).max(32));
            let small = tex(ssize.0, ssize.1, DXGI_FORMAT_R8G8B8A8_UNORM, srb | D3D11_BIND_UNORDERED_ACCESS.0)?;
            let grid = ((ssize.0 - 16) / 8, (ssize.1 - 16) / 8);
            // at the small copy's size, each pixel holding its block's value (blocks start 8 px in), so the shader samples
            // them at the picture's own coordinates
            let lock = tex(ssize.0, ssize.1, DXGI_FORMAT_R32_FLOAT, srb)?;
            let flow = tex(ssize.0, ssize.1, DXGI_FORMAT_R32G32_FLOAT, srb)?;
            let pano = tex(PANO_W, PANO_H, DXGI_FORMAT_R8G8B8A8_UNORM, srb | D3D11_BIND_UNORDERED_ACCESS.0)?;
            let pano_uav = uav(&pano)?;
            ctx.ClearUnorderedAccessViewFloat(&pano_uav, &[0.0; 4]);
            let cs = |src: &str| -> Result<ID3D11ComputeShader> { let c = compile(src, s!("cs"), s!("cs_5_0"))?; let mut x = None; dev.CreateComputeShader(bytes(&c), None, Some(&mut x))?; Ok(x.unwrap()) };
            let (small_cs, pano_cs) = (cs(SMALL)?, cs(PANO)?);
            let mut smp = None;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut smp))?;
            Ok(Frames { cur_srv: srv(&cur)?, cur, prev_srv: srv(&prev)?, prev, score_srv: srv(&score)?, score_uav,
                small_srv: srv(&small)?, small_uav: uav(&small)?, small, ssize, lock_srv: srv(&lock)?, lock, flow_srv: srv(&flow)?, flow, grid,
                pano_srv: srv(&pano)?, pano_uav, small_cs, pano_cs, cb: cbuffer(dev, 32)?, smp: smp.unwrap() })
        }
    }
    /// the small copy of the newest real frame
    pub fn shrink(&self, ctx: &ID3D11DeviceContext, size: (i32, i32)) {
        unsafe {
            ctx.UpdateSubresource(&self.cb, 0, None, [size.0 as f32, size.1 as f32, self.ssize.0 as f32, self.ssize.1 as f32, 0.0, 0.0, 0.0, 0.0].as_ptr() as *const _, 0, 0);
            ctx.CSSetShader(&self.small_cs, None);
            ctx.CSSetShaderResources(0, Some(&[Some(self.cur_srv.clone())]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(self.small_uav.clone())), None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Dispatch(self.ssize.0.div_ceil(8), self.ssize.1.div_ceil(8), 1);
            ctx.CSSetShaderResources(0, Some(&[None]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        }
    }
    /// the newest real frame into the panorama, where its camera pointed (absolute yaw, pitch), only the columns it covers
    pub fn to_pano(&self, ctx: &ID3D11DeviceContext, size: (i32, i32), f: f32, fori: (f32, f32), stamp: u8) {
        let half = (size.0 as f32 / 2.0 / f).atan() + 0.1;
        let x0 = ((fori.0 - half) / std::f32::consts::TAU).rem_euclid(1.0) * PANO_W as f32;
        let cols = (2.0 * half / std::f32::consts::TAU * PANO_W as f32).ceil() as u32 + 2;
        unsafe {
            ctx.UpdateSubresource(&self.cb, 0, None, [fori.0, fori.1, f, x0.floor(), size.0 as f32, size.1 as f32, stamp as f32, 0.0].as_ptr() as *const _, 0, 0);
            ctx.CSSetShader(&self.pano_cs, None);
            ctx.CSSetShaderResources(0, Some(&[Some(self.cur_srv.clone()), Some(self.score_srv.clone())]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(self.pano_uav.clone())), None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.CSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            ctx.Dispatch(cols.min(PANO_W).div_ceil(8), PANO_H / 8, 1);
            ctx.CSSetShaderResources(0, Some(&[None, None]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        }
    }
    /// the per-block grids from the last measurement: locked (0..1) and left-over motion (px/s)
    pub fn grids(&self, ctx: &ID3D11DeviceContext, lock: &[f32], flow: &[(f32, f32)]) {
        let (gx, gy) = (self.grid.0 as usize, self.grid.1 as usize);
        if lock.len() != gx * gy || flow.len() != gx * gy { return; }
        let (sw, shh) = (self.ssize.0 as usize, self.ssize.1 as usize);
        let at = |x: usize, y: usize| (y.saturating_sub(8) / 8).min(gy - 1) * gx + (x.saturating_sub(8) / 8).min(gx - 1);
        let mut l = Vec::with_capacity(sw * shh); let mut f = Vec::with_capacity(sw * shh * 2);
        for y in 0..shh { for x in 0..sw { let k = at(x, y); l.push(lock[k]); f.push(flow[k].0); f.push(flow[k].1); } }
        unsafe {
            ctx.UpdateSubresource(&self.lock, 0, None, l.as_ptr() as *const _, sw as u32 * 4, 0);
            ctx.UpdateSubresource(&self.flow, 0, None, f.as_ptr() as *const _, sw as u32 * 8, 0);
        }
    }
}

pub struct Learn { cs: ID3D11ComputeShader, cb: ID3D11Buffer }
impl Learn {
    pub fn new(dev: &ID3D11Device) -> Result<Self> {
        let c = compile(LEARN, s!("cs"), s!("cs_5_0"))?;
        let mut cs = None;
        unsafe { dev.CreateComputeShader(bytes(&c), None, Some(&mut cs))? };
        Ok(Learn { cs: cs.unwrap(), cb: cbuffer(dev, 16)? })
    }
    /// one vote per pixel: did it stay the same between the previous and the newest real frame while the camera turned
    pub fn vote(&self, ctx: &ID3D11DeviceContext, fr: &Frames, size: (i32, i32), rate: f32) {
        unsafe {
            ctx.UpdateSubresource(&self.cb, 0, None, [rate, 0.0, 0.0, 0.0].as_ptr() as *const _, 0, 0);
            ctx.CSSetShader(&self.cs, None);
            ctx.CSSetShaderResources(0, Some(&[Some(fr.cur_srv.clone()), Some(fr.prev_srv.clone())]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(fr.score_uav.clone())), None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Dispatch(((size.0 + 7) / 8) as u32, ((size.1 + 7) / 8) as u32, 1);
            ctx.CSSetShaderResources(0, Some(&[None, None]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upscaling_fills_the_screen_keeping_the_shape() {
        let f = Fitting::upscale((1280, 720), (2560, 1440), 0.5);
        assert_eq!((f.scale, f.off), (2.0, (0.0, 0.0)));
        let f = Fitting::upscale((1280, 960), (2560, 1440), 0.5);   // 4:3 on 16:9: bars on the sides
        assert_eq!(f.scale, 1.5);
        assert_eq!(f.off, (320.0, 0.0));
    }
}
