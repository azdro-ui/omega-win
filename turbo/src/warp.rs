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
Texture2D src : register(t0); Texture2D<float> mask : register(t1); SamplerState smp : register(s0);
cbuffer C : register(b0) { float2 delta; float f; float use_hud; float2 size; float flat; float scale; float2 off; float sharp; float pad; };
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) { V o; o.uv = float2((id << 1) & 2, id & 2); o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1); return o; }
float hud(float2 p) {
    int2 i = int2(p);
    float m = mask.Load(int3(i, 0));
    m = max(m, mask.Load(int3(i + int2(2, 0), 0))); m = max(m, mask.Load(int3(i - int2(2, 0), 0)));
    m = max(m, mask.Load(int3(i + int2(0, 2), 0))); m = max(m, mask.Load(int3(i - int2(0, 2), 0)));
    return m;
}
// where the real frame showed what the camera sees now at p: rotate the ray (yaw about the vertical, then pitch)
float2 source(float2 p) {
    if (flat > 0.5) return p + f * delta;
    float2 c = size * 0.5;
    float3 d = float3(p - c, f);
    float cy = cos(delta.x), sy = sin(delta.x);
    d = float3(d.x * cy + d.z * sy, d.y, -d.x * sy + d.z * cy);
    float cp = cos(delta.y), sp = sin(delta.y);
    d = float3(d.x, d.y * cp + d.z * sp, -d.y * sp + d.z * cp);
    if (d.z <= 1e-3) return float2(-1e6, -1e6);
    return c + f * d.xy / d.z;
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
    float4 d = c - src.SampleLevel(smp, q / size, 1.0);
    c += d * sharp * saturate(1.0 - 4.0 * max(abs(d.r), max(abs(d.g), abs(d.b))));
    return saturate(c);
}
float4 ps(V i) : SV_Target {
    float2 p = (i.pos.xy - off) / scale;   // this screen pixel, in the game's own pixels
    if (p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y) return float4(0, 0, 0, 1);   // bars around another aspect ratio
    if (use_hud > 0.5 && hud(p) > 0.7) return pick(p);
    float2 q = source(p);
    if (use_hud > 0.5) {
        float2 dir = q - p; float l = length(dir); dir = l > 0.01 ? dir / l : float2(1, 0);
        [loop] for (int k = 0; k < 16 && hud(q) > 0.7; k++) q += dir * 3;
    }
    float outside = max(max(-q.x, q.x - size.x), max(-q.y, q.y - size.y));
    if (outside > 0) return src.SampleLevel(smp, saturate(q / size), min(5.0, 1.0 + outside / 10.0));
    return pick(q);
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
fn compile(src: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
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
fn bytes(b: &ID3DBlob) -> &[u8] { unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) } }
fn cbuffer(dev: &ID3D11Device, bytes: u32) -> Result<ID3D11Buffer> {
    let mut cb = None;
    unsafe { dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: bytes, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))? };
    Ok(cb.unwrap())
}

/// how the camera moved since the real frame, and how to draw it
#[derive(Clone, Copy)]
pub struct View { pub yaw: f32, pub pitch: f32, pub f: f32, pub hud: bool, pub flat: bool }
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

pub struct Warp { vs: ID3D11VertexShader, ps: ID3D11PixelShader, smp: ID3D11SamplerState, cb: ID3D11Buffer }

impl Warp {
    pub fn new(dev: &ID3D11Device) -> Result<Self> {
        unsafe {
            let (v, p) = (compile(DRAW, s!("vs"), s!("vs_5_0"))?, compile(DRAW, s!("ps"), s!("ps_5_0"))?);
            let (mut vs, mut ps, mut smp) = (None, None, None);
            dev.CreateVertexShader(bytes(&v), None, Some(&mut vs))?;
            dev.CreatePixelShader(bytes(&p), None, Some(&mut ps))?;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut smp))?;
            Ok(Warp { vs: vs.unwrap(), ps: ps.unwrap(), smp: smp.unwrap(), cb: cbuffer(dev, 48)? })
        }
    }
    pub fn draw(&self, ctx: &ID3D11DeviceContext, rtv: &ID3D11RenderTargetView, src: &ID3D11ShaderResourceView, mask: &ID3D11ShaderResourceView, size: (i32, i32), v: View, fit: Fitting) {
        unsafe {
            let c = [v.yaw, v.pitch, v.f, v.hud as i32 as f32, size.0 as f32, size.1 as f32, v.flat as i32 as f32, fit.scale, fit.off.0, fit.off.1, fit.sharp, 0.0];
            ctx.UpdateSubresource(&self.cb, 0, None, c.as_ptr() as *const _, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: fit.out.0 as f32, Height: fit.out.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(src.clone()), Some(mask.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

/// The per-size textures: the newest real frame (with mips, for the blurred edges), the previous one, the HUD score.
pub struct Frames {
    pub cur: ID3D11Texture2D, pub cur_srv: ID3D11ShaderResourceView,
    pub prev: ID3D11Texture2D, prev_srv: ID3D11ShaderResourceView,
    pub score_srv: ID3D11ShaderResourceView, score_uav: ID3D11UnorderedAccessView,
}
impl Frames {
    pub fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, w: i32, h: i32) -> Result<Self> {
        unsafe {
            let tex = |fmt, mips, bind: i32, misc: i32| -> Result<ID3D11Texture2D> {
                let d = D3D11_TEXTURE2D_DESC { Width: w as u32, Height: h as u32, MipLevels: mips, ArraySize: 1, Format: fmt, SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT, BindFlags: bind as u32, MiscFlags: misc as u32, ..Default::default() };
                let mut t = None; dev.CreateTexture2D(&d, None, Some(&mut t))?; Ok(t.unwrap())
            };
            let srv = |t: &ID3D11Texture2D| -> Result<ID3D11ShaderResourceView> { let mut v = None; dev.CreateShaderResourceView(t, None, Some(&mut v))?; Ok(v.unwrap()) };
            use windows::Win32::Graphics::Dxgi::Common::*;
            let cur = tex(DXGI_FORMAT_B8G8R8A8_UNORM, 6, D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0, D3D11_RESOURCE_MISC_GENERATE_MIPS.0)?;
            let prev = tex(DXGI_FORMAT_B8G8R8A8_UNORM, 1, D3D11_BIND_SHADER_RESOURCE.0, 0)?;
            let score = tex(DXGI_FORMAT_R32_FLOAT, 1, D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_UNORDERED_ACCESS.0, 0)?;
            let mut uav = None; dev.CreateUnorderedAccessView(&score, None, Some(&mut uav))?;
            let uav = uav.unwrap();
            ctx.ClearUnorderedAccessViewFloat(&uav, &[0.0; 4]);
            Ok(Frames { cur_srv: srv(&cur)?, cur, prev_srv: srv(&prev)?, prev, score_srv: srv(&score)?, score_uav: uav })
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
