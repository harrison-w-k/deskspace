//! Reads Wallpaper Engine's `scene.pkg` files and the `.tex` pictures inside them.
//!
//! They come from strangers on the internet, so every length is checked before it is used.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

/// More than any real scene needs for one file or picture.
const MOST: usize = 512 << 20;

pub struct Package {
    file: File,
    start: u64,
    /// Name -> offset after `start`, and length.
    files: HashMap<String, (u32, u32)>,
}

fn broken() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl Package {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let number = |file: &mut File| -> io::Result<u32> {
            let mut b = [0; 4];
            file.read_exact(&mut b)?;
            Ok(u32::from_le_bytes(b))
        };
        let text = |file: &mut File| -> io::Result<String> {
            let len = number(file)? as usize;
            if len > 4096 {
                return Err(broken());
            }
            let mut b = vec![0; len];
            file.read_exact(&mut b)?;
            Ok(String::from_utf8_lossy(&b).into_owned())
        };
        if !text(&mut file)?.starts_with("PKGV") {
            return Err(broken());
        }
        let mut files = HashMap::new();
        for _ in 0..number(&mut file)? {
            let name = text(&mut file)?;
            files.insert(name, (number(&mut file)?, number(&mut file)?));
        }
        let start = file.stream_position()?;
        Ok(Self { file, start, files })
    }

    pub fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        let &(offset, len) = self.files.get(name)?;
        if len as usize > MOST {
            return None;
        }
        self.file.seek(SeekFrom::Start(self.start + offset as u64)).ok()?;
        let mut data = vec![];
        (&self.file).take(len as u64).read_to_end(&mut data).ok()?;
        (data.len() == len as usize).then_some(data)
    }

    /// These files often hold raw line breaks inside strings, which JSON doesn't allow.
    pub fn json(&mut self, name: &str) -> Option<serde_json::Value> {
        let mut data = self.read(name)?;
        data.iter_mut().filter(|b| **b < b' ').for_each(|b| *b = b' ');
        serde_json::from_str(String::from_utf8_lossy(&data).trim_start_matches('\u{feff}')).ok()
    }

    /// The scene description; it has one of two names.
    pub fn scene(&mut self) -> Option<serde_json::Value> {
        self.json("scene.json").or_else(|| self.json("gifscene.json"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pixels {
    Rgba,
    Bc1,
    Bc2,
    Bc3,
    Rg,
    R,
    /// A whole PNG or JPEG file.
    File,
}

impl Pixels {
    /// Bytes per pixel, or per 4x4 block.
    pub fn unit(self) -> usize {
        match self {
            Self::Rgba => 4,
            Self::Bc1 => 8,
            Self::Bc2 | Self::Bc3 => 16,
            Self::Rg => 2,
            Self::R => 1,
            Self::File => 0,
        }
    }
    fn blocks(self) -> bool {
        matches!(self, Self::Bc1 | Self::Bc2 | Self::Bc3)
    }
    pub fn stride(self, w: u32) -> usize {
        self.unit() * if self.blocks() { w.div_ceil(4) as usize } else { w as usize }
    }
    fn len(self, w: u32, h: u32) -> usize {
        self.stride(w) * if self.blocks() { h.div_ceil(4) as usize } else { h as usize }
    }
}

pub struct Image {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// One picture of an animation: which image, for how long, and where in it (corner, across, down; 0..1).
pub struct Frame {
    pub image: usize,
    pub seconds: f32,
    pub at: [f32; 2],
    pub axes: [f32; 4],
}

pub struct Tex {
    pub pixels: Pixels,
    pub images: Vec<Image>,
    /// How much of the image is picture; the rest is padding.
    pub used: [f32; 2],
    /// Full size of the picture, or of one frame of it.
    pub size: (f64, f64),
    pub frames: Vec<Frame>,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn size(&mut self) -> Option<u32> {
        self.int().and_then(|n| u32::try_from(n).ok())
    }
    fn float(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    /// "TEXB0003" and a zero: the number in it.
    fn version(&mut self, name: &str) -> Option<u32> {
        let tag = self.take(9)?;
        std::str::from_utf8(&tag[..8]).ok()?.strip_prefix(name)?.parse().ok()
    }
}

impl Tex {
    /// `shown` is how many pixels across it will be shown; not many more than that are kept where possible.
    pub fn read(data: &[u8], shown: f64) -> Option<Self> {
        let mut r = Reader(data);
        (r.version("TEXV")?, r.version("TEXI")?);
        let (format, flags) = (r.int()?, r.int()?);
        r.take(8)?;
        let (w, h) = (r.size()?, r.size()?);
        let scale = if flags & 4 != 0 { 1.0 } else { shown / w.max(1) as f64 };
        r.take(4)?;
        let version = r.version("TEXB")?;
        let count = r.size()?;
        let file = version >= 3 && r.int()? != -1;
        if version >= 4 && r.int()? != 0 {
            return None; // a video
        }
        let pixels = match format {
            _ if file => Pixels::File,
            0 => Pixels::Rgba,
            4 => Pixels::Bc3,
            6 => Pixels::Bc2,
            7 => Pixels::Bc1,
            8 => Pixels::Rg,
            9 => Pixels::R,
            _ => return None,
        };
        let (mut images, mut whole) = (vec![], vec![]);
        for _ in 0..count {
            // Each is stored at several sizes, largest first.
            let mut best: Option<(u32, u32, bool, usize, &[u8])> = None;
            let mut first = (0, 0);
            for level in 0..r.size()? {
                let (w, h) = (r.size()?, r.size()?);
                let (packed, full) = if version >= 2 { (r.int()? == 1, r.size()? as usize) } else { (false, 0) };
                let len = r.size()? as usize;
                let bytes = r.take(len)?;
                if level == 0 {
                    first = (w, h);
                    if w == 0 || h == 0 {
                        return None;
                    }
                }
                if level == 0 || w as f64 >= first.0 as f64 * scale {
                    best = Some((w, h, packed, full, bytes));
                }
            }
            let (w, h, packed, full, bytes) = best?;
            if w == 0 || h == 0 || w > 16384 || h > 16384 || full > MOST {
                return None;
            }
            let data = if packed { unpack(bytes, full)? } else { bytes.to_vec() };
            if pixels != Pixels::File && data.len() < pixels.len(w, h) {
                return None;
            }
            let mut image = Image { w, h, data };
            if matches!(pixels, Pixels::Rgba | Pixels::Rg | Pixels::R) {
                while image.w as f64 / 2.0 >= first.0 as f64 * scale && image.w % 2 == 0 && image.h % 2 == 0 {
                    halve(&mut image, pixels.unit());
                }
            }
            whole.push((first.0 as f32, first.1 as f32));
            images.push(image);
        }
        let &(across, down) = whole.first()?;
        let mut tex = Self {
            pixels,
            images,
            used: [(w as f32 / across).min(1.0), (h as f32 / down).min(1.0)],
            size: (w as f64, h as f64),
            frames: vec![],
        };
        if flags & 4 != 0 {
            tex.frames = frames(&mut r, &whole)?;
            let f = tex.frames.first()?;
            let (across, down) = whole[f.image];
            let length = |a: f32, b: f32| (a * across).hypot(b * down) as f64;
            tex.size = (length(f.axes[0], f.axes[1]), length(f.axes[2], f.axes[3]));
        }
        Some(tex)
    }
}

/// `whole` is the size of each image.
fn frames(r: &mut Reader, whole: &[(f32, f32)]) -> Option<Vec<Frame>> {
    let version = r.version("TEXS")?;
    let count = r.size()?;
    if version >= 3 {
        r.take(8)?;
    }
    let mut all = vec![];
    for _ in 0..count {
        let (image, seconds) = (r.size()? as usize, r.float()?);
        let mut n = [0.0; 6];
        for n in &mut n {
            *n = if version == 1 { r.int()? as f32 } else { r.float()? };
        }
        let [x, y, w, skew_y, skew_x, h] = n;
        let image = image.min(whole.len() - 1);
        let (across, down) = whole[image];
        all.push(Frame {
            image,
            seconds: seconds.clamp(0.001, 60.0),
            at: [x / across, y / down],
            axes: [w / across, skew_y / down, skew_x / across, h / down],
        });
    }
    Some(all)
}

fn halve(image: &mut Image, unit: usize) {
    let (w, h) = (image.w as usize / 2, image.h as usize / 2);
    let row = w * 2 * unit;
    let mut small = Vec::with_capacity(w * h * unit);
    for y in 0..h {
        for x in 0..w {
            for c in 0..unit {
                let at = y * 2 * row + x * 2 * unit + c;
                let d = &image.data;
                let sum = d[at] as u16 + d[at + unit] as u16 + d[at + row] as u16 + d[at + row + unit] as u16;
                small.push(((sum + 2) / 4) as u8);
            }
        }
    }
    *image = Image { w: w as u32, h: h as u32, data: small };
}

/// LZ4 block format.
fn unpack(mut from: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    let byte = |from: &mut &[u8]| {
        let (&b, rest) = from.split_first()?;
        *from = rest;
        Some(b)
    };
    let length = |from: &mut &[u8], start: u8| {
        let mut n = start as usize;
        if start == 15 {
            loop {
                let b = byte(from)?;
                n += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while !from.is_empty() {
        let token = byte(&mut from)?;
        let plain = length(&mut from, token >> 4)?;
        let (copy, rest) = from.split_at_checked(plain)?;
        out.extend_from_slice(copy);
        from = rest;
        if from.is_empty() {
            break;
        }
        let back = byte(&mut from)? as usize | (byte(&mut from)? as usize) << 8;
        let n = length(&mut from, token & 15)? + 4;
        let start = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + n > size {
            return None;
        }
        for i in start..start + n {
            out.push(out[i]);
        }
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_lz4_and_refuses_damaged_data() {
        // "abcd", then 8 bytes from 4 back, then "!".
        let packed = [0x44, b'a', b'b', b'c', b'd', 4, 0, 0x10, b'!'];
        assert_eq!(unpack(&packed, 13).unwrap(), b"abcdabcdabcd!");
        assert!(unpack(&packed, 12).is_none());
        assert!(unpack(&packed[..6], 13).is_none());
        assert!(unpack(&[0x04, 9, 0], 13).is_none());
    }

    fn tex(flags: i32, size: (i32, i32), picture: (i32, i32), data: &[u8]) -> Vec<u8> {
        let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
        for n in [0, flags, size.0, size.1, picture.0, picture.1, 0] {
            t.extend(n.to_le_bytes());
        }
        t.extend(b"TEXB0003\0");
        for n in [1, -1, 1, size.0, size.1, 0, 0, data.len() as i32] {
            t.extend(n.to_le_bytes());
        }
        t.extend(data);
        t
    }

    #[test]
    fn reads_a_padded_picture_at_the_size_it_is_shown() {
        let data: Vec<u8> = (0..4 * 4 * 4).map(|i| i as u8).collect();
        let t = Tex::read(&tex(0, (4, 4), (3, 2), &data), 3.0).unwrap();
        assert_eq!((t.images[0].w, t.used, t.size), (4, [0.75, 0.5], (3.0, 2.0)));
        let t = Tex::read(&tex(0, (4, 4), (3, 2), &data), 1.5).unwrap();
        assert_eq!((t.images[0].w, t.images[0].data[0], t.used), (2, 10, [0.75, 0.5]));
    }

    #[test]
    fn a_cut_off_picture_is_refused() {
        let whole = tex(0, (4, 4), (4, 4), &[7; 64]);
        assert!((0..whole.len()).all(|n| Tex::read(&whole[..n], 4.0).is_none()));
        assert!(Tex::read(&tex(0, (4, 4), (4, 4), &[7; 60]), 4.0).is_none());
    }

    #[test]
    fn reads_animation_frames() {
        let mut t = tex(4, (4, 2), (4, 2), &[7; 32]);
        t.extend(b"TEXS0003\0");
        for n in [1, 2, 2] {
            t.extend(i32::to_le_bytes(n));
        }
        t.extend(0i32.to_le_bytes());
        for n in [0.1f32, 2.0, 0.0, 2.0, 0.0, 0.0, 2.0] {
            t.extend(n.to_le_bytes());
        }
        let t = Tex::read(&t, 1.0).unwrap();
        assert_eq!((t.size, t.frames[0].at, t.frames[0].axes), ((2.0, 2.0), [0.5, 0.0], [0.5, 0.0, 0.0, 1.0]));
    }
}
