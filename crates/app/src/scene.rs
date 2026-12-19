//! Wallpaper Engine scenes: pictures in layers, each with its effects.
//!
//! Shown: picture, plain and see-through layers, their effects from `effect()`, animated pictures, and depth.
//! Not shown: particles, text, sound, 3D models, scripts and the other effects.

use crate::{
    gpu::{Gpu, Part, made},
    view::{DISTANCE, Eye},
};
use deskspace_core::{
    layout::inverse,
    package::{Frame, Package, Pixels, Tex},
};
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, f64::consts::TAU, path::Path, rc::Rc};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{Direct3D11::*, Dxgi::Common::*},
    },
    core::{Error, Interface, Result},
};

const MOST_OPS: usize = 8;

/// As in scene.hlsl.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GpuOp {
    kind: u32,
    mode: u32,
    used: [f32; 2],
    values: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GpuLayer {
    corners: [[f32; 4]; 4],
    at: [f32; 2],
    count: u32,
    blend: u32,
    axes: [f32; 4],
    tint: [f32; 4],
    from_behind: u32,
    grey: u32,
    flow: [f32; 2],
    ops: [GpuOp; MOST_OPS],
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Scroll = 1,
    Sway,
    Waves,
    Ripple,
    Shake,
    Flow,
    Spin,
    Perspective,
    Depth,
    Pulse = 16,
    Opacity,
    Tint,
}

/// What an effect is at a moment, in seconds.
type Values = Box<dyn Fn(f64) -> [[f32; 4]; 4]>;

struct Op {
    kind: Kind,
    mode: u32,
    mask: Option<Rc<Picture>>,
    /// The ripple pattern or depth map.
    other: Option<Rc<Picture>>,
    values: Values,
}

struct Picture {
    views: Vec<ID3D11ShaderResourceView>,
    used: [f32; 2],
    size: (f64, f64),
    frames: Vec<Frame>,
    grey: u32,
}

#[derive(Clone, Copy)]
struct Affine {
    x: [f64; 2],
    y: [f64; 2],
    at: [f64; 2],
}

impl Affine {
    fn of(object: &Value) -> Self {
        let (at, scale, angle) = (
            triple(&object["origin"], [0.0; 3]),
            triple(&object["scale"], [1.0; 3]),
            triple(&object["angles"], [0.0; 3])[2],
        );
        let (s, c) = angle.sin_cos();
        Self { x: [c * scale[0], s * scale[0]], y: [-s * scale[1], c * scale[1]], at: [at[0], at[1]] }
    }
    fn on(&self, p: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| self.x[i] * p[0] + self.y[i] * p[1] + self.at[i])
    }
    fn then(&self, inner: &Self) -> Self {
        let turned = |v: [f64; 2]| [0, 1].map(|i| self.x[i] * v[0] + self.y[i] * v[1]);
        Self { x: turned(inner.x), y: turned(inner.y), at: self.on(inner.at) }
    }
    fn scale(&self) -> (f64, f64) {
        (self.x[0].hypot(self.x[1]), self.y[0].hypot(self.y[1]))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Content {
    Picture,
    Plain,
    /// What has been drawn so far, in the layer's own rectangle or on the whole scene.
    Behind,
    Everything,
}

/// How far each corner sways at a moment, for effects that bend the layer instead of its picture.
type Corners = Box<dyn Fn(f64) -> [[f64; 2]; 4]>;

struct Layer {
    content: Content,
    picture: Option<Rc<Picture>>,
    world: Affine,
    size: (f64, f64),
    /// The rectangle's middle, seen from the layer's origin.
    middle: [f64; 2],
    tint: [f32; 4],
    blend: u32,
    additive: bool,
    /// 1 at the glass, 0 farthest away; None when the scene is flat.
    near: Option<[f64; 2]>,
    ops: Vec<Op>,
    sway: Option<Corners>,
}

/// A copy of what is drawn so far, and its size.
struct Copied {
    size: (u32, u32),
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

pub struct Scene {
    pub size: (f64, f64),
    pub time: f32,
    /// Whether it changes by itself.
    pub moving: bool,
    clear: [f32; 4],
    layers: Vec<Layer>,
    white: ID3D11ShaderResourceView,
    copied: RefCell<Vec<Copied>>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    buffer: ID3D11Buffer,
    over: ID3D11BlendState,
    add: ID3D11BlendState,
    tiled: ID3D11SamplerState,
}

/// Settings are plain values, or objects that also say which user option or script changes them.
fn plain(v: &Value) -> &Value {
    match v {
        Value::Object(o) => o.get("value").map_or(&Value::Null, plain),
        _ => v,
    }
}

fn numbers(v: &Value) -> Vec<f64> {
    let all: Vec<f64> = match plain(v) {
        Value::Number(n) => n.as_f64().into_iter().collect(),
        Value::Bool(b) => vec![*b as u8 as f64],
        Value::String(s) => s.split_whitespace().map_while(|n| n.parse().ok()).collect(),
        _ => vec![],
    };
    if all.iter().all(|n| n.is_finite()) { all } else { vec![] }
}

fn number(v: &Value, default: f64) -> f64 {
    numbers(v).first().copied().unwrap_or(default)
}

fn pair(v: &Value, default: [f64; 2]) -> [f64; 2] {
    match numbers(v)[..] {
        [x, y, ..] => [x, y],
        [x] => [x, x],
        _ => default,
    }
}

fn triple(v: &Value, default: [f64; 3]) -> [f64; 3] {
    numbers(v).get(..3).map_or(default, |n| [n[0], n[1], n[2]])
}

fn shown(v: &Value) -> bool {
    plain(v).as_bool().unwrap_or(true)
}

fn turn([x, y]: [f64; 2], angle: f64) -> [f64; 2] {
    let (s, c) = angle.sin_cos();
    [x * c - y * s, x * s + y * c]
}

/// An angle that has grown for hours loses its precision as a 32-bit number.
fn angle(a: f64) -> f32 {
    a.rem_euclid(TAU) as f32
}

/// The slow and fast waves that Wallpaper Engine's plants sway with.
fn sway(speed: f64, t: f64) -> ([f64; 4], [f64; 4]) {
    (
        [1.0, -0.16161616, 0.0083333, -0.00019841].map(|k| k * speed * t),
        [-0.5, 0.041666666, -0.0013888889, 0.000024801587].map(|k| 0.4 + k * speed * t),
    )
}

fn bent(v: f64, power: f64) -> f64 {
    v.abs().powf(power) * v.signum()
}

/// A number 0..1 that drifts at random.
fn drift(t: f64) -> f64 {
    let at = |i: f64| ((i * 12.9898).sin() * 43758.5453).rem_euclid(1.0);
    let f = t.rem_euclid(1.0);
    at(t.floor()) * (1.0 - f) + at(t.floor() + 1.0) * f
}

/// Maps where a point lands when the unit square is stretched onto four corners back to the point.
fn unstretch([p0, p1, p2, p3]: [[f64; 2]; 4]) -> Option<[[f32; 4]; 4]> {
    let (dx1, dy1) = (p1[0] - p2[0], p1[1] - p2[1]);
    let (dx2, dy2) = (p3[0] - p2[0], p3[1] - p2[1]);
    let (sx, sy) = (p0[0] - p1[0] + p2[0] - p3[0], p0[1] - p1[1] + p2[1] - p3[1]);
    let det = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
    let row = |i: usize| [p1[i] - p0[i] + g * p1[i], p3[i] - p0[i] + h * p3[i], p0[i]];
    let ([a, b, c], [d, e, f]) = (row(0), row(1));
    let whole = a * (e - f * h) - b * (d - f * g) + c * (d * h - e * g);
    let inverse = [
        [e - f * h, c * h - b, b * f - c * e],
        [f * g - d, a - c * g, c * d - a * f],
        [d * h - e * g, b * g - a * h, a * e - b * d],
    ];
    let mut out = [[0.0; 4]; 4];
    for (to, from) in out.iter_mut().zip(inverse) {
        for (to, from) in to.iter_mut().zip(from) {
            *to = (from / whole) as f32;
        }
    }
    out.iter().flatten().all(|n| n.is_finite()).then_some(out)
}

struct Loader<'a> {
    gpu: &'a Gpu,
    package: Package,
    /// By name and pixels across.
    pictures: HashMap<(String, u64), Option<Rc<Picture>>>,
}

impl Loader<'_> {
    /// `across` is how many pixels of the screen it will cover.
    fn picture(&mut self, name: &str, across: f64) -> Option<Rc<Picture>> {
        let across = across.ceil().clamp(1.0, 16384.0);
        let key = (name.to_string(), across as u64);
        if let Some(done) = self.pictures.get(&key) {
            return done.clone();
        }
        let loaded = self.load(name, across).map(Rc::new);
        self.pictures.insert(key, loaded.clone());
        loaded
    }

    fn load(&mut self, name: &str, across: f64) -> Option<Picture> {
        let tex = Tex::read(&self.package.read(&format!("materials/{name}.tex"))?, across)?;
        let format = match tex.pixels {
            Pixels::Rgba => DXGI_FORMAT_R8G8B8A8_UNORM,
            Pixels::Bc1 => DXGI_FORMAT_BC1_UNORM,
            Pixels::Bc2 => DXGI_FORMAT_BC2_UNORM,
            Pixels::Bc3 => DXGI_FORMAT_BC3_UNORM,
            Pixels::Rg => DXGI_FORMAT_R8G8_UNORM,
            Pixels::R => DXGI_FORMAT_R8_UNORM,
            Pixels::File => DXGI_FORMAT_B8G8R8A8_UNORM,
        };
        let mut views = vec![];
        for i in &tex.images {
            views.push(if tex.pixels == Pixels::File {
                let most = if tex.frames.is_empty() { across / tex.size.0 * i.w.max(i.h) as f64 } else { 16384.0 };
                let (data, w, h) = self.gpu.decode(&i.data, most.ceil().max(1.0) as u32).ok()?;
                self.gpu.texture(format, w, h, w * 4, &data).ok()?
            } else {
                self.gpu.texture(format, i.w, i.h, tex.pixels.stride(i.w) as u32, &i.data).ok()?
            });
        }
        let grey = match tex.pixels {
            Pixels::Rg => 1,
            Pixels::R => 2,
            _ => 0,
        };
        Some(Picture { views, used: tex.used, size: tex.size, frames: tex.frames, grey })
    }

    /// The picture a layer's model names, and how it goes over what is behind it.
    fn material(&mut self, model: &Value) -> Option<(String, bool)> {
        let material = self.package.json(model["material"].as_str()?)?;
        let pass = &material["passes"][0];
        Some((pass["textures"][0].as_str()?.to_string(), pass["blending"] == "additive"))
    }

    /// None for an effect DeskSpace doesn't have.
    fn effect(&mut self, effect: &Value, size: (f64, f64), across: f64) -> Option<Op> {
        let pass = &effect["passes"][0];
        let settings = &pass["constantshadervalues"];
        let get = |name: &str| {
            // Older scenes spell the same settings in other ways.
            let old = format!("ui_editor_properties_{name}");
            let same = |k: &str| k.eq_ignore_ascii_case(name) || k == old;
            settings.as_object().and_then(|o| o.iter().find(|(k, _)| same(k))).map_or(Value::Null, |(_, v)| v.clone())
        };
        let one = |name: &str, default: f64| number(&get(name), default);
        let two = |name: &str, default: [f64; 2]| pair(&get(name), default);
        let colour = |name: &str, default: [f64; 3]| {
            let [r, g, b] = triple(&get(name), default).map(|c| c as f32);
            [r, g, b, 0.0]
        };
        let combo = |name: &str, default: u64| pass["combos"][name].as_u64().unwrap_or(default);
        let named = |i: usize| pass["textures"][i].as_str().unwrap_or_default().to_string();
        let aspect = size.0 / size.1.max(1.0);
        let none = [0.0f32; 4];
        let (mut mask_at, mut other_at, mut mode) = (1, 0, 0);
        let f = |v: f64| v as f32;

        let file = effect["file"].as_str()?;
        let (kind, values): (Kind, Values) = match file.rsplit('/').nth(1)? {
            "scroll" => {
                let speed = ["speedx", "speedy"].map(|n| {
                    let old = one(if n == "speedx" { "speed_x" } else { "speed_y" }, 0.2);
                    let s = one(n, old);
                    s * s.abs()
                });
                let repeat = two("repeat", [1.0; 2]);
                let wrap = move |i: usize, t: f64| f((speed[i] * t).rem_euclid(1.0 / repeat[i].abs().max(1e-3)));
                (
                    Kind::Scroll,
                    Box::new(move |t| [[wrap(0, t), wrap(1, t), f(repeat[0]), f(repeat[1])], none, none, none]),
                )
            }
            "foliagesway" => {
                let (strength, phase, power) = (one("strength", 0.4), one("phase", 0.5), one("power", 1.0));
                let (speed, scale, dir) = (one("speeduv", 5.0), one("scale", 0.05), one("scrolldirection", 0.0));
                let wide = aspect * one("ratio", 0.3).max(1e-3);
                let reach = turn([1.0 / wide, wide], dir);
                // The noise picture Wallpaper Engine uses has 256 steps.
                let a = [f(strength * strength * 0.005), f(scale * 256.0), f(phase), f(power)];
                let d = [f(reach[0]), f(reach[1]), f(dir), 0.0];
                let values = move |t| {
                    let (s, c) = sway(speed, t);
                    [a, s.map(angle), c.map(angle), d]
                };
                (Kind::Sway, Box::new(values))
            }
            "waterwaves" => {
                let (speed, scale, strength) = (one("speed", 5.0), one("scale", 200.0), one("strength", 0.1));
                let (dir, power) = (turn([0.0, 1.0], one("direction", 0.0)), one("exponent", 1.0));
                let b = [f(dir[0]), f(dir[1]), 0.0, 0.0];
                (
                    Kind::Waves,
                    Box::new(move |t| [[f(scale), f(strength * strength), angle(t * speed), f(power)], b, none, none]),
                )
            }
            "waterripple" => {
                other_at = 2;
                let (moves, scale, ratio) = (one("animationspeed", 0.15), one("scale", 1.0), one("ratio", 1.0));
                let (speed, strength) = (one("scrollspeed", 0.0), one("ripplestrength", 0.1));
                let dir = turn([0.0, 1.0], one("scrolldirection", 0.0)).map(|d| d * speed * speed);
                let by = [scale * aspect, scale * ratio];
                let values = move |t: f64| {
                    let own = t * moves * moves;
                    let at = |i: usize, own: f64| f(((own + dir[i] * t) * by[i]).rem_euclid(1.0));
                    let b = [f(by[0]), f(by[1]), f(strength * strength), 0.0];
                    [[at(0, own), at(1, own), at(0, -own), at(1, -own)], b, none, none]
                };
                (Kind::Ripple, Box::new(values))
            }
            "shake" => {
                let (speed, strength) = (one("speed", 1.0), one("strength", 0.1));
                let (bounds, friction) = (two("bounds", [0.0, 1.0]), two("friction", [1.0; 2]));
                let (noisy, direction) = (combo("NOISE", 0) != 0, combo("DIRECTION", 0));
                let silent = combo("AUDIOPROCESSING", 0) != 0;
                let wave = move |a: f64| {
                    let s = a.sin() * 0.498 + 0.5;
                    if a.cos() >= 0.0 { s.powf(friction[1]) } else { 1.0 - (1.0 - s).powf(friction[0]) }
                };
                let values = move |t: f64| {
                    let o = match (silent, noisy) {
                        (true, _) => return [none; 4],
                        (_, true) => sway(speed, t).0.map(wave).iter().sum::<f64>() * 0.5,
                        _ => wave(speed * t),
                    };
                    let o = ((o - bounds[0]) / (bounds[1] - bounds[0]).max(1e-6)).clamp(0.0, 1.0);
                    let o = [o * 2.0 - 1.0, o, o - 1.0][direction.min(2) as usize];
                    [[f(o * strength * strength), 0.0, 0.0, 0.0], none, none, none]
                };
                (Kind::Shake, Box::new(values))
            }
            "waterflow" => {
                let (speed, strength, soft) = (one("speed", 1.0), one("strength", 1.0), one("feather", 0.4));
                let values = move |t: f64| {
                    let at = |from: f64| f((t * speed + from).rem_euclid(1.0) - 0.5);
                    let between = (2.0 * at(0.0).abs() as f64 - 0.5 + soft) / (2.0 * soft).max(1e-6);
                    let between = between.clamp(0.0, 1.0);
                    let much = f(strength * 0.1);
                    [[at(0.0) * much, at(0.5) * much, f(between * between * (3.0 - 2.0 * between)), 0.0], none, none, none]
                };
                (Kind::Flow, Box::new(values))
            }
            "spin" => {
                let (speed, middle, phase) = (one("speed", 1.0), two("center", [0.5; 2]), one("phase", 0.0));
                // Older scenes have no such settings: there the whole picture turns.
                let size = if get("center").is_null() { f64::MAX } else { one("size", 0.1) };
                let b = [f(size), f(one("ratio", 1.0).max(1e-3)), 0.0, 0.0];
                let c = [f(one("angle", 0.0)), 0.0, 0.0, 0.0];
                let values =
                    move |t| [[angle(speed * t + phase * TAU), f(middle[0]), f(middle[1]), f(aspect)], b, c, none];
                (Kind::Spin, Box::new(values))
            }
            "perspective" => {
                let corners = [
                    two("point0", [0.0, 0.0]),
                    two("point1", [1.0, 0.0]),
                    two("point2", [1.0, 1.0]),
                    two("point3", [0.0, 1.0]),
                ];
                let rows = unstretch(corners)?;
                (Kind::Perspective, Box::new(move |_| rows))
            }
            // How far it goes depends on the viewer, so `draw` fills it in.
            "depthparallax" => {
                (mask_at, other_at) = (0, 1);
                (Kind::Depth, Box::new(move |_| [none; 4]))
            }
            "pulse" => {
                mask_at = 2;
                mode = combo("BLENDMODE", 9);
                let (speed, phase, amount) = (one("speed", 3.0), one("phase", 0.0), one("amount", 1.0));
                let (bounds, power) = (two("bounds", [0.0, 1.0]), one("power", 1.0));
                let (noise_speed, noise) = (one("noisespeed", 0.5), one("noiseamount", 0.0));
                let silent = combo("AUDIOPROCESSING", 0) != 0;
                let (low, high) = (colour("tintlow", [1.0; 3]), colour("tinthigh", [1.0; 3]));
                let flags = [combo("PULSECOLOR", 1) as f32, combo("PULSEALPHA", 0) as f32];
                let values = move |t: f64| {
                    let wave = (t * speed + phase - TAU / 4.0).sin() * 0.5 + 0.5;
                    let wave = ((wave - bounds[0]) / (bounds[1] - bounds[0]).max(1e-6)).clamp(0.0, 1.0);
                    let wave = wave * wave * (3.0 - 2.0 * wave) * amount + drift(t * noise_speed * 21.0) * noise;
                    let wave = if silent { 0.0 } else { wave.max(0.0).powf(power) };
                    [[f(wave), flags[0], flags[1], 0.0], low, high, none]
                };
                (Kind::Pulse, Box::new(values))
            }
            "opacity" => {
                let alpha = f(one("alpha", 1.0));
                (Kind::Opacity, Box::new(move |_| [[alpha, 0.0, 0.0, 0.0], none, none, none]))
            }
            "tint" => {
                mode = combo("BLENDMODE", 30);
                let (alpha, to) = (f(one("alpha", 1.0)), colour("color", [1.0, 0.0, 0.0]));
                (Kind::Tint, Box::new(move |_| [[alpha, 0.0, 0.0, 0.0], to, none, none]))
            }
            _ => return None,
        };
        let mask = match named(mask_at) {
            name if mask_at > 0 && !name.is_empty() && !name.starts_with("util/") => self.picture(&name, across),
            _ => None,
        };
        // These two do nothing without a map of where to go.
        if matches!(kind, Kind::Shake | Kind::Flow) && mask.is_none() {
            return None;
        }
        let other = match other_at {
            0 => None,
            i => Some(self.picture(&named(i), if kind == Kind::Ripple { f64::MAX } else { across })?),
        };
        Some(Op { kind, mode: mode as u32, mask, other, values })
    }
}

/// The old and the "vertex" kind of foliagesway move the corners of the layer.
fn corner_sway(effect: &Value) -> Option<Corners> {
    let pass = &effect["passes"][0];
    let v = &pass["constantshadervalues"];
    let old = !v["Strength"].is_null();
    if !effect["file"].as_str()?.contains("/foliagesway/") || !(old || pass["combos"]["MODE"] == 1) {
        return None;
    }
    let get = |name: &str, default: f64| number(&v[if old { name.to_string() } else { name.to_lowercase() }], default);
    let strength = if old { get("Strength", 100.0) } else { get("Strength", 0.4) * 100.0 };
    let (speed, phase, power) = (get("Speed", 1.0), get("Phase", 0.0), get("Power", 1.0));
    let direction = pair(&v["directionweights"], [1.0, 0.2]);
    let weights = numbers(&v["cornerweights"]);
    let weight = move |i: usize| weights.get(i).copied().unwrap_or([1.0, 1.0, 0.0, 0.0][i]).clamp(0.0, 1.0);
    Some(Box::new(move |t| {
        let (s, c) = sway(speed, t);
        let by = [(s, direction[0]), (c, direction[1])]
            .map(|(waves, d)| waves.iter().map(|a| bent((a + phase).sin(), power)).sum::<f64>() * strength * d);
        // Weights go around the corners; corners here go row by row.
        [0, 1, 3, 2].map(|i| by.map(|b| b * weight(i)))
    }))
}

impl Scene {
    /// `density` says how many pixels of the screens one of the scene covers, given its size.
    pub fn open(gpu: &Gpu, path: &Path, time: f32, density: impl Fn((f64, f64)) -> f64) -> Result<Self> {
        let wrong = |what: &str| Error::new(E_FAIL, format!("{}: {what}", path.display()));
        let mut package = Package::open(path).map_err(|e| wrong(&e.to_string()))?;
        let scene = package.scene().ok_or_else(|| wrong("no scene in it"))?;
        let mut load = Loader { gpu, package, pictures: HashMap::new() };
        let objects = scene["objects"].as_array().map(Vec::as_slice).unwrap_or_default();
        let general = &scene["general"];
        let flat = &general["orthogonalprojection"];

        let size = if flat["auto"] == true {
            // As large as its first picture.
            let first = objects.iter().find_map(|o| {
                let model = load.package.json(o["image"].as_str()?)?;
                let (name, _) = load.material(&model)?;
                Some(load.picture(&name, f64::MAX)?.size)
            });
            load.pictures.clear();
            first.unwrap_or_default()
        } else {
            (number(&flat["width"], 0.0), number(&flat["height"], 0.0))
        };
        if !(size.0 >= 1.0 && size.1 >= 1.0) {
            return Err(wrong("a 3D scene, which DeskSpace can't show"));
        }
        let density = density(size);

        let by_id: HashMap<i64, &Value> = objects.iter().filter_map(|o| Some((o["id"].as_i64()?, o))).collect();
        let mut layers = vec![];
        for object in objects {
            // The object, then what it hangs on, and so on. Bounded, in case a scene ties a knot.
            let line = std::iter::successors(Some(object), |o| by_id.get(&o["parent"].as_i64()?).copied()).take(32);
            let line: Vec<_> = line.collect();
            if line.iter().any(|o| !shown(&o["visible"])) {
                continue;
            }
            let world = line.iter().map(|o| Affine::of(o)).reduce(|inner, outer| outer.then(&inner));
            let depth = pair(&line[line.len() - 1]["parallaxDepth"], [1.0; 2]).map(|d| d.max(0.0));
            if let Some(world) = world
                && let Some(layer) = layer(&mut load, object, world, depth, density)
            {
                layers.push(layer);
            }
        }
        if layers.is_empty() {
            return Err(wrong("nothing in it that DeskSpace can show"));
        }

        // Depth is only relative in these scenes: the nearest layer goes to the glass.
        let depths = |i: usize| layers.iter().filter_map(move |l: &Layer| l.near.map(|n| n[i]));
        let most = [0, 1].map(|i| depths(i).fold(0.0, f64::max));
        let deep = shown(&general["cameraparallax"])
            && general["cameraparallax"] != Value::Null
            && [0, 1].iter().any(|&i| depths(i).fold(f64::MAX, f64::min) < most[i] - 0.005);
        for l in &mut layers {
            l.near = l.near.filter(|_| deep).map(|n| [0, 1].map(|i| if most[i] > 0.0 { n[i] / most[i] } else { 1.0 }));
        }
        let changes = |l: &Layer| {
            let still = |o: &Op| matches!(o.kind, Kind::Perspective | Kind::Depth | Kind::Opacity | Kind::Tint);
            l.sway.is_some()
                || l.ops.iter().any(|o| !still(o))
                || l.picture.as_ref().is_some_and(|p| p.frames.len() > 1)
        };

        let d = &gpu.device;
        let blend = |to| {
            let mut desc = D3D11_BLEND_DESC::default();
            desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_SRC_ALPHA,
                DestBlend: to,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ZERO,
                DestBlendAlpha: D3D11_BLEND_ONE,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut state = None;
            unsafe { d.CreateBlendState(&desc, Some(&mut state))? };
            made(state)
        };
        let [r, g, b] = triple(&general["clearcolor"], [0.0; 3]).map(|c| c as f32);
        let (mut vs, mut ps, mut buffer, mut tiled) = (None, None, None, None);
        unsafe {
            d.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs_layer.cso")), None, Some(&mut vs))?;
            d.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps_layer.cso")), None, Some(&mut ps))?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<GpuLayer>() as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            d.CreateBuffer(&desc, None, Some(&mut buffer))?;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
                AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
                AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
                ..Default::default()
            };
            d.CreateSamplerState(&desc, Some(&mut tiled))?;
        }
        Ok(Self {
            size,
            time,
            moving: layers.iter().any(changes),
            clear: [r, g, b, 1.0],
            layers,
            white: gpu.texture(DXGI_FORMAT_R8G8B8A8_UNORM, 1, 1, 4, &[255; 4])?,
            copied: RefCell::default(),
            vs: made(vs)?,
            ps: made(ps)?,
            buffer: made(buffer)?,
            over: blend(D3D11_BLEND_INV_SRC_ALPHA)?,
            add: blend(D3D11_BLEND_ONE)?,
            tiled: made(tiled)?,
        })
    }

    pub fn draw(&self, gpu: &Gpu, part: &Part, eye: Eye, target: &ID3D11RenderTargetView) -> Result<()> {
        let (ctx, t) = (&gpu.ctx, self.time as f64);
        // How far things `d` mm behind the glass move, in parts of the scene; as `picture_slide` in the shader.
        let slide = |d: f64| {
            let place = [(part.crop.w, part.place.w), (part.crop.h, part.place.h)];
            [0, 1].map(|i| {
                let mm = (part.canvas[i] / 2.0 - eye[i]) as f64 * d / (DISTANCE as f64 + d);
                let spare = part.slack[i] as f64;
                if spare > 0.0 { spare * (mm * place[i].0 / place[i].1 / spare).tanh() } else { 0.0 }
            })
        };
        let (near, far) = (slide(40.0), slide(250.0));
        let onto = inverse(&part.glass(eye));
        unsafe {
            ctx.ClearRenderTargetView(target, &self.clear);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.buffer.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.buffer.clone())]));
            ctx.PSSetSamplers(1, Some(&[Some(self.tiled.clone())]));
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
        }
        for l in &self.layers {
            let has_depth = l.ops.iter().any(|o| o.kind == Kind::Depth);
            let by = match l.near {
                _ if l.content == Content::Everything => [0.0; 2],
                Some(n) => [0, 1].map(|i| near[i] * n[i] + far[i] * (1.0 - n[i])),
                None if has_depth => [0.0; 2],
                None => slide(150.0),
            };
            let sway = l.sway.as_ref().map_or([[0.0; 2]; 4], |s| s(t));
            let mut g = GpuLayer {
                count: l.ops.len() as u32,
                blend: l.blend,
                tint: l.tint,
                axes: [1.0, 0.0, 0.0, 1.0],
                from_behind: matches!(l.content, Content::Behind | Content::Everything) as u32,
                ..Default::default()
            };
            for (i, corner) in g.corners.iter_mut().enumerate() {
                let (u, v) = ((i & 1) as f64, (i >> 1) as f64);
                let at = if l.content == Content::Everything {
                    [u, v]
                } else {
                    let x = l.middle[0] + (u - 0.5) * l.size.0 + sway[i][0];
                    let y = l.middle[1] + (0.5 - v) * l.size.1 + sway[i][1];
                    let [x, y] = l.world.on([x, y]);
                    [x / self.size.0 - by[0], 1.0 - y / self.size.1 - by[1]]
                };
                let p = [(at[0] - part.crop.x) / part.crop.w, (at[1] - part.crop.y) / part.crop.h];
                let [x, y, w] = onto.map(|r| r[0] * p[0] + r[1] * p[1] + r[2]);
                *corner = [x * 2.0 - w, w - y * 2.0, 0.0, w].map(|v| v as f32);
            }
            // Not on this monitor.
            let outside = |i: usize, sign: f32| g.corners.iter().all(|c| c[i] * sign >= c[3]);
            if [0, 1].iter().any(|&i| outside(i, 1.0) || outside(i, -1.0)) {
                continue;
            }

            let mut image = self.white.clone();
            if let Some(p) = &l.picture {
                let mut view = 0;
                if p.frames.is_empty() {
                    g.axes = [p.used[0], 0.0, 0.0, p.used[1]];
                } else {
                    let length: f32 = p.frames.iter().map(|f| f.seconds).sum();
                    let mut left = t.rem_euclid(length as f64) as f32;
                    let now = p.frames.iter().find(|f| {
                        left -= f.seconds;
                        left < 0.0
                    });
                    let now = now.unwrap_or(&p.frames[0]);
                    (g.at, g.axes, view) = (now.at, now.axes, now.image);
                }
                (image, g.grey) = (p.views[view].clone(), p.grey);
            }
            // Pictures, what is behind, eight masks, ripples, depth.
            let mut views: [Option<ID3D11ShaderResourceView>; 12] = Default::default();
            views[0] = Some(image);
            for (i, op) in l.ops.iter().enumerate() {
                let mut values = (op.values)(t);
                match op.kind {
                    Kind::Flow => g.flow = [1.0, values[0][2]],
                    Kind::Depth => {
                        // Black is 400 mm behind white, as with any other picture that has a depth map.
                        let more = if l.near.is_some() { [far[0] - near[0], far[1] - near[1]] } else { slide(400.0) };
                        let scale = l.world.scale();
                        let part = [
                            more[0] * self.size.0 / (l.size.0 * scale.0).max(1.0),
                            more[1] * self.size.1 / (l.size.1 * scale.1).max(1.0),
                        ];
                        values[0] = [part[0] as f32, part[1] as f32, 0.0, 0.0];
                    }
                    _ => {}
                }
                let map = if op.kind == Kind::Depth { &op.other } else { &op.mask };
                let used = map.as_ref().map_or([1.0; 2], |m| m.used);
                g.ops[i] = GpuOp { kind: op.kind as u32, mode: op.mode, used, values };
                views[2 + i] = Some(op.mask.as_ref().map_or(&self.white, |m| &m.views[0]).clone());
                if let Some(other) = &op.other {
                    views[if op.kind == Kind::Depth { 11 } else { 10 }] = Some(other.views[0].clone());
                }
            }
            unsafe {
                if g.from_behind != 0 || l.blend != 0 {
                    // It can't be bound for reading while the copy is written.
                    ctx.PSSetShaderResources(1, Some(&[None]));
                    views[1] = Some(self.copy(gpu, target, part.pixels)?);
                }
                ctx.UpdateSubresource(&self.buffer, 0, None, (&raw const g).cast(), 0, 0);
                ctx.PSSetShaderResources(0, Some(&views));
                ctx.OMSetBlendState(if l.additive { &self.add } else { &self.over }, None, u32::MAX);
                ctx.Draw(6, 0);
            }
        }
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[const { None }; 12]));
            ctx.OMSetBlendState(None, None, u32::MAX);
        }
        Ok(())
    }

    /// Copies what is drawn so far, to read from while drawing over it.
    pub fn copy(&self, gpu: &Gpu, target: &ID3D11RenderTargetView, size: (u32, u32)) -> Result<ID3D11ShaderResourceView> {
        let mut all = self.copied.borrow_mut();
        if !all.iter().any(|c| c.size == size) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let (mut texture, mut view) = (None, None);
            unsafe {
                gpu.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
                let texture: ID3D11Texture2D = made(texture)?;
                gpu.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
                all.push(Copied { size, texture, view: made(view)? });
            }
        }
        let c = all.iter().find(|c| c.size == size).ok_or_else(|| Error::from(E_FAIL))?;
        unsafe { gpu.ctx.CopyResource(&c.texture, &target.GetResource()?.cast::<ID3D11Texture2D>()?) };
        Ok(c.view.clone())
    }
}

fn layer(load: &mut Loader, object: &Value, world: Affine, depth: [f64; 2], density: f64) -> Option<Layer> {
    let image = object["image"].as_str()?;
    let content = match image.strip_prefix("models/util/") {
        None => Content::Picture,
        Some("solidlayer.json") => Content::Plain,
        Some("composelayer.json") => Content::Behind,
        Some("fullscreenlayer.json") => Content::Everything,
        Some(_) => return None,
    };
    let model = if content == Content::Picture { load.package.json(image)? } else { Value::Null };
    let mut size = match pair(&object["size"], [0.0; 2]) {
        [w, h] if w > 0.0 && h > 0.0 => (w, h),
        _ => (number(&model["width"], 0.0), number(&model["height"], 0.0)),
    };
    let known = |size: (f64, f64)| size.0 > 0.0 && size.1 > 0.0;
    let scale = world.scale();
    // Whichever direction is stretched more decides how sharp the picture has to be.
    let across = |w: f64| w * scale.0.max(scale.1) * density;
    let (mut picture, mut additive) = (None, false);
    if content == Content::Picture {
        let (name, adds) = load.material(&model)?;
        let found = load.picture(&name, if known(size) { across(size.0) } else { f64::MAX })?;
        if !known(size) {
            size = found.size;
        }
        (picture, additive) = (Some(found), adds);
    } else if content == Content::Everything {
        size = (1920.0, 1080.0);
    }
    if !known(size) {
        return None;
    }

    let (mut ops, mut sway) = (vec![], None);
    for effect in object["effects"].as_array().into_iter().flatten().filter(|e| shown(&e["visible"])) {
        if let Some(s) = corner_sway(effect) {
            sway = Some(s);
        } else if let Some(op) = load.effect(effect, size, across(size.0)) {
            ops.push(op);
        } else if content != Content::Picture {
            // Without the effect that gives it its looks, it would be a white box or a copy of the scene.
            return None;
        }
    }
    ops.truncate(MOST_OPS);
    if ops.is_empty() && matches!(content, Content::Behind | Content::Everything) {
        return None;
    }

    let [r, g, b] = triple(&object["color"], [1.0; 3]).map(|c| (c * number(&object["brightness"], 1.0)) as f32);
    let alpha = number(&object["alpha"], 1.0) as f32;
    if alpha <= 0.0 {
        return None;
    }
    let mode = number(&object["colorBlendMode"], 0.0) as u32;
    let adds = matches!(mode, 9 | 31);
    let side = object["alignment"].as_str().unwrap_or_default();
    let toward = |less: &str, more: &str| side.contains(less) as i8 as f64 - side.contains(more) as i8 as f64;
    Some(Layer {
        content,
        picture,
        world,
        size,
        middle: [toward("left", "right") * size.0 / 2.0, toward("bottom", "top") * size.1 / 2.0],
        tint: [r, g, b, alpha],
        blend: if adds { 0 } else { mode },
        additive: additive || adds,
        near: Some(depth),
        ops,
        sway,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_come_plain_or_wrapped() {
        assert_eq!(triple(&json!("1 0.5 0"), [0.0; 3]), [1.0, 0.5, 0.0]);
        assert_eq!(number(&json!({"user": "speed", "value": {"script": "", "value": 2}}), 0.0), 2.0);
        assert_eq!(pair(&json!("nonsense"), [3.0, 4.0]), [3.0, 4.0]);
        assert!(!shown(&json!({"user": "a", "value": false})) && shown(&Value::Null));
    }

    #[test]
    fn children_turn_and_grow_with_their_parent() {
        let parent = Affine::of(&json!({"origin": "100 50 0", "scale": "2 2 1", "angles": "0 0 1.5707963267948966"}));
        let child = Affine::of(&json!({"origin": "10 0 0"}));
        let [x, y] = parent.then(&child).on([5.0, 0.0]);
        assert!((x - 100.0).abs() < 1e-9 && (y - 80.0).abs() < 1e-9, "{x} {y}");
    }

    #[test]
    fn a_stretched_square_maps_back() {
        let corners = [[0.1, 0.0], [0.8, 0.1], [0.9, 1.0], [0.0, 0.9]];
        let m = unstretch(corners).unwrap();
        for (p, want) in corners.iter().zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]) {
            let row = |i: usize| m[i][0] as f64 * p[0] + m[i][1] as f64 * p[1] + m[i][2] as f64;
            assert!(row(2) > 0.0);
            assert!((row(0) / row(2) - want[0]).abs() < 1e-5 && (row(1) / row(2) - want[1]).abs() < 1e-5);
        }
        assert!(unstretch([[0.0; 2]; 4]).is_none());
    }
}
