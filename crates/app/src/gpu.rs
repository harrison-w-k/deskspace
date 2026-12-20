//! Draws the part of an image, video or effect that one monitor shows.

use crate::{
    scene::Scene,
    video::Video,
    view::{DISTANCE, Eye},
};
use deskspace_core::{
    Config, Monitor, Rect, Wallpaper,
    config::{EFFECTS, EffectLook, Follow, Look},
    layout::{Angle, Framing, Glass, canvas, crop, glass},
};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{E_FAIL, GENERIC_READ, HMODULE},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Imaging::*,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPVARIANT},
    },
    core::{Error, HSTRING, Interface, Result, w},
};

/// Effects start here, so a still and the moving version begin with the same frame.
pub const EFFECT_START: f32 = 20.0;

/// Compiled apart, so the driver only ever sees the one that is shown.
macro_rules! effects {
    ($($i:literal)*) => { [$(include_bytes!(concat!(env!("OUT_DIR"), "/effect_", $i, ".cso"))),*] };
}
static SHADERS: [&[u8]; EFFECTS.len()] = effects!(0 1 2 3 4 5 6 7 8 9 10 11);
/// Effects with lines and edges, which need every pixel. The others are soft.
const FINE: [u32; 2] = [3, 9];
const SAME: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
/// How much larger than the screens a picture is drawn when it follows the viewer.
const SPARE: f64 = 1.12;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Frame {
    crop: [f32; 4],
    place: [f32; 4],
    canvas: [f32; 2],
    time: f32,
    _pad: f32,
    used: [f32; 2],
    full_range: u32,
    bt601: u32,
    eye: [f32; 3],
    has_depth: u32,
    home: [f32; 3],
    amount: f32,
    slack: [f32; 4],
    glass: [[f32; 4]; 3],
    look: [[f32; 4]; 3],
    tones: [[f32; 4]; 3],
}

pub enum Source {
    /// `depth` says how near each part is: white near, black far.
    Image { view: ID3D11ShaderResourceView, size: (f64, f64), depth: Option<ID3D11ShaderResourceView> },
    Video(Video),
    Effect { shader: ID3D11PixelShader, index: u32, time: f32, look: EffectLook },
    Scene(Box<Scene>),
}

pub struct Gpu {
    pub device: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_image: ID3D11PixelShader,
    ps_video: ID3D11PixelShader,
    frame: ID3D11Buffer,
}

/// Unwraps an out-parameter that Windows filled in.
pub fn made<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::from(E_FAIL))
}

impl Gpu {
    pub fn new() -> Result<Self> {
        unsafe {
            // The power-saving GPU: plenty for this, and it lets a laptop's big one sleep.
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter: IDXGIAdapter1 = factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)?;
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let (device, ctx) = (made::<ID3D11Device>(device)?, made::<ID3D11DeviceContext>(ctx)?);
            // Media Foundation decodes on its own threads with this device.
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let _ = device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1);

            let mut vs = None;
            device.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs_main.cso")), None, Some(&mut vs))?;
            let mut frame = None;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Frame>() as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&desc, None, Some(&mut frame))?;
            let mut sampler = None;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            device.CreateSamplerState(&desc, Some(&mut sampler))?;
            ctx.PSSetSamplers(0, Some(&[sampler]));
            Ok(Self {
                vs: made(vs)?,
                ps_image: pixel(&device, include_bytes!(concat!(env!("OUT_DIR"), "/ps_image.cso")))?,
                ps_video: pixel(&device, include_bytes!(concat!(env!("OUT_DIR"), "/ps_video.cso")))?,
                frame: made(frame)?,
                device,
                ctx,
            })
        }
    }

    pub fn open(&self, config: &Config, mons: &[Monitor]) -> Result<Source> {
        match &config.wallpaper {
            Wallpaper::Windows | Wallpaper::Black => Err(E_FAIL.into()),
            Wallpaper::Image { path } => {
                let (view, size) = self.load_image(path)?;
                // "photo.jpg" with "photo.depth.png" beside it.
                let depth = ["png", "jpg"].map(|e| path.with_extension(format!("depth.{e}")));
                let depth = depth.iter().find(|d| d.exists()).and_then(|d| self.load_image(d).ok()).map(|d| d.0);
                Ok(Source::Image { view, size, depth })
            }
            Wallpaper::Video { path } => Ok(Source::Video(Video::open(&self.device, path)?)),
            Wallpaper::Effect { name } => {
                let index = EFFECTS.iter().position(|e| e == name).unwrap_or(0);
                let shader = pixel(&self.device, SHADERS[index])?;
                Ok(Source::Effect { shader, index: index as u32, time: EFFECT_START, look: effect_look(config) })
            }
            Wallpaper::Scene { path } => {
                let canvas = canvas(mons);
                // Pixels of the sharpest monitor that one of the scene covers.
                let density = |size| {
                    let part = |m: &Monitor| m.px.w as f64 / (self::crop(canvas, m.mm, size, framing(config)).w * size.0);
                    mons.iter().map(part).fold(0.0, f64::max)
                };
                Ok(Source::Scene(Box::new(Scene::open(self, path, EFFECT_START, density)?)))
            }
        }
    }

    fn load_image(&self, path: &Path) -> Result<(ID3D11ShaderResourceView, (f64, f64))> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let file = HSTRING::from(path);
            let decoder = wic.CreateDecoderFromFilename(&file, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            // GPUs take textures up to 16384 across; 8192 is already far more than the screens show.
            let (pixels, w, h) = read(&wic, &decoder, 8192)?;
            let mut texture = None;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                ..Default::default()
            };
            self.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: ID3D11Texture2D = made(texture)?;
            self.ctx.UpdateSubresource(&texture, 0, None, pixels.as_ptr().cast(), w * 4, 0);
            let mut view = None;
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            let view = made(view)?;
            self.ctx.GenerateMips(&view);
            Ok((view, (w as f64, h as f64)))
        }
    }

    /// A PNG or JPEG in memory, as BGRA no larger than `most` on either side.
    pub fn decode(&self, file: &[u8], most: u32) -> Result<(Vec<u8>, u32, u32)> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromMemory(file)?;
            let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            read(&wic, &decoder, most)
        }
    }

    /// A picture that never changes, at one size only.
    pub fn texture(&self, format: DXGI_FORMAT, w: u32, h: u32, stride: u32, data: &[u8]) -> Result<ID3D11ShaderResourceView> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr().cast(), SysMemPitch: stride, SysMemSlicePitch: 0 };
        let (mut texture, mut view) = (None, None);
        unsafe {
            self.device.CreateTexture2D(&desc, Some(&data), Some(&mut texture))?;
            self.device.CreateShaderResourceView(&made::<ID3D11Texture2D>(texture)?, None, Some(&mut view))?;
        }
        made(view)
    }

    pub fn target(&self, texture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut view = None;
        unsafe { self.device.CreateRenderTargetView(texture, None, Some(&mut view))? };
        made(view)
    }

    pub fn draw(&self, source: &Source, part: &Part, eye: Eye, target: &ID3D11RenderTargetView) -> Result<()> {
        let viewport = D3D11_VIEWPORT {
            Width: part.pixels.0 as f32,
            Height: part.pixels.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        unsafe {
            self.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.RSSetViewports(Some(&[viewport]));
        }
        if let Source::Scene(scene) = source {
            scene.draw(self, part, eye, target)?;
            unsafe { self.ctx.OMSetRenderTargets(None, None) };
            if part.look != SAME {
                // Its layers blend with each other, so colours are changed once they are all there.
                let drawn = scene.copy(self, target, part.pixels)?;
                let crop = [0.0, 0.0, 1.0, 1.0];
                let frame = Frame { crop, place: crop, home: [0.0, 0.0, DISTANCE], glass: SAME, look: part.look, ..Default::default() };
                self.fill(&self.ps_image, &[Some(drawn), None], &frame, target);
            }
            return Ok(());
        }
        let mut frame = Frame {
            crop: f32s(part.crop),
            place: f32s(part.place),
            canvas: part.canvas,
            used: [1.0, 1.0],
            eye,
            home: [part.canvas[0] / 2.0, part.canvas[1] / 2.0, DISTANCE],
            slack: [part.slack[0], part.slack[1], part.focus[0], part.focus[1]],
            glass: part.glass(eye).map(|r| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0]),
            look: part.look,
            ..Default::default()
        };
        match source {
            Source::Image { view, depth, .. } => {
                frame.has_depth = depth.is_some() as u32;
                self.fill(&self.ps_image, &[Some(view.clone()), depth.clone()], &frame, target);
            }
            Source::Video(v) => {
                (frame.used, frame.full_range, frame.bt601) = (v.used, v.full_range as u32, v.bt601 as u32);
                self.fill(&self.ps_video, &v.views, &frame, target);
            }
            Source::Effect { shader, time, look, .. } => {
                (frame.time, frame.amount) = (*time, look.amount);
                if let Some(tones) = look.colors {
                    // The 1 says there are any.
                    frame.tones = tones.map(|c| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]);
                }
                self.fill(shader, &[None, None], &frame, target);
            }
            Source::Scene(_) => unreachable!(),
        }
        Ok(())
    }

    /// Runs a shader over every pixel of `target`.
    fn fill(
        &self,
        shader: &ID3D11PixelShader,
        views: &[Option<ID3D11ShaderResourceView>; 2],
        frame: &Frame,
        target: &ID3D11RenderTargetView,
    ) {
        unsafe {
            self.ctx.PSSetShaderResources(0, Some(views));
            self.ctx.UpdateSubresource(&self.frame, 0, None, (&raw const *frame).cast(), 0, 0);
            self.ctx.PSSetConstantBuffers(0, Some(&[Some(self.frame.clone())]));
            self.ctx.VSSetShader(&self.vs, None);
            self.ctx.PSSetShader(shader, None);
            self.ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            self.ctx.Draw(3, 0);
            // A decoder can't write to a texture that is still bound.
            self.ctx.PSSetShaderResources(0, Some(&[None, None]));
            self.ctx.OMSetRenderTargets(None, None);
        }
    }
}

fn pixel(device: &ID3D11Device, code: &[u8]) -> Result<ID3D11PixelShader> {
    let mut ps = None;
    unsafe { device.CreatePixelShader(code, None, Some(&mut ps))? };
    made(ps)
}

/// The first picture of a file, upright, as BGRA.
unsafe fn read(wic: &IWICImagingFactory, decoder: &IWICBitmapDecoder, most: u32) -> Result<(Vec<u8>, u32, u32)> {
    unsafe {
        let first = decoder.GetFrame(0)?;
        let mut source: IWICBitmapSource = first.cast()?;
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        let shrink = (most as f64 / w.max(h) as f64).min(1.0);
        if shrink < 1.0 {
            (w, h) = (((w as f64 * shrink) as u32).max(1), ((h as f64 * shrink) as u32).max(1));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        source = converter.cast()?;
        // Phone photos are stored sideways with a note saying which way is up.
        let mut tag = PROPVARIANT::default();
        let turned = first
            .GetMetadataQueryReader()
            .and_then(|m| m.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut tag))
            .ok()
            .and_then(|_| u16::try_from(&tag).ok());
        let turn = match turned {
            Some(3) => WICBitmapTransformRotate180,
            Some(6) => WICBitmapTransformRotate90,
            Some(8) => WICBitmapTransformRotate270,
            _ => WICBitmapTransformRotate0,
        };
        if turn != WICBitmapTransformRotate0 {
            // Rotating needs random access, which a streaming decoder only fakes slowly.
            let cached = wic.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
            let rotator = wic.CreateBitmapFlipRotator()?;
            rotator.Initialize(&cached, turn)?;
            source = rotator.cast()?;
            source.GetSize(&mut w, &mut h)?;
        }
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        source.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok((pixels, w, h))
    }
}

fn f32s(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

fn framing(config: &Config) -> Framing {
    let f = config.framing;
    if config.follow == Follow::Nothing {
        return f;
    }
    // Keep a border out of sight on every side, for the picture to move into.
    let k = 1.0 / SPARE;
    Framing { zoom: f.zoom * SPARE, pan_x: f.pan_x * k, pan_y: f.pan_y * k }
}

fn look(config: &Config, m: &Monitor) -> [[f32; 4]; 3] {
    config.colors.get(&m.key).filter(|l| **l != Look::default()).map_or(SAME, Look::matrix)
}

/// How the effect shown is drawn. Edited by hand or not, what comes back is in range.
pub fn effect_look(config: &Config) -> EffectLook {
    let Wallpaper::Effect { name } = &config.wallpaper else { return EffectLook::default() };
    let look = config.effects.get(name).copied().unwrap_or_default();
    EffectLook { speed: look.speed.clamp(0.0, 3.0), amount: look.amount.clamp(0.0, 1.0), ..look }
}

/// What one monitor shows.
pub struct Part {
    pub crop: Rect,
    pub place: Rect,
    pub canvas: [f32; 2],
    /// Spare picture around all monitors, as a fraction of it, to move into when the point of view does.
    pub slack: [f32; 2],
    /// The middle of the primary monitor, where an effect puts what matters most, in mm like `place`.
    focus: [f32; 2],
    /// Size it is drawn at.
    pub pixels: (u32, u32),
    angle: Angle,
    look: [[f32; 4]; 3],
}

impl Part {
    /// `lean` draws no more pixels than the picture has there; the desktop scales it up.
    pub fn of(m: &Monitor, all: &[Monitor], source: &Source, config: &Config, lean: bool) -> Self {
        let canvas = canvas(all);
        let picture = match source {
            Source::Image { size, .. } => *size,
            Source::Video(v) => (v.size.0 as f64, v.size.1 as f64),
            Source::Effect { .. } => (canvas.w, canvas.h),
            Source::Scene(s) => s.size,
        };
        let framing = self::framing(config);
        let whole = self::crop(canvas, canvas, picture, framing);
        let slack = [whole.x.min(1.0 - whole.right()).max(0.0) as f32, whole.y.min(1.0 - whole.bottom()).max(0.0) as f32];
        let crop = self::crop(canvas, m.mm, picture, framing);
        let full = (m.px.w as u32, m.px.h as u32);
        let pixels = match source {
            _ if !lean => full,
            Source::Effect { index, .. } if FINE.contains(index) => full,
            Source::Effect { .. } => (full.0.div_ceil(2), full.1.div_ceil(2)),
            _ => (
                full.0.min((crop.w * picture.0).ceil() as u32).max(1),
                full.1.min((crop.h * picture.1).ceil() as u32).max(1),
            ),
        };
        let first = all.iter().find(|m| m.primary).unwrap_or(m).mm;
        let focus = [(first.x + first.w / 2.0 - canvas.x) as f32, (first.y + first.h / 2.0 - canvas.y) as f32];
        let place = Rect { x: m.mm.x - canvas.x, y: m.mm.y - canvas.y, ..m.mm };
        Self { crop, place, canvas: [canvas.w as f32, canvas.h as f32], slack, focus, pixels, angle: m.angle, look: look(config, m) }
    }

    /// Which point of the flat wall, in parts of `place`, is seen through a point of the monitor.
    pub fn glass(&self, eye: Eye) -> Glass {
        glass(self.place, self.angle, eye.map(|v| v as f64))
    }

    /// Takes on changed colours while playing.
    pub fn recolour(&mut self, config: &Config, m: &Monitor) {
        self.look = look(config, m);
    }
}
