//! Decodes a looping video on the GPU. No sound is ever opened.

use crate::gpu::made;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct3D::D3D11_SRV_DIMENSION_TEXTURE2DARRAY,
            Direct3D11::*,
            Dxgi::Common::*,
        },
        Media::MediaFoundation::*,
        System::Com::StructuredStorage::PROPVARIANT,
    },
    core::{GUID, HSTRING, Interface, Result},
};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// 100 ns units, Media Foundation's clock.
pub const SECOND: i64 = 10_000_000;

pub struct Video {
    reader: IMFSourceReader,
    ctx: ID3D11DeviceContext,
    device: ID3D11Device,
    start: i64,
    /// Brightness and colour planes of the current frame.
    pub views: [Option<ID3D11ShaderResourceView>; 2],
    /// Keeps the decoder from reusing the current frame's texture.
    held: Option<IMFSample>,
    /// Used when the decoder's own textures can't be read by a shader.
    copy: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
    /// Part of the decoded texture that holds picture.
    pub used: [f32; 2],
    pub full_range: bool,
    pub bt601: bool,
}

impl Video {
    pub fn open(device: &ID3D11Device, path: &Path) -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = made(manager)?;
            manager.ResetDevice(device, token)?;
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 5)?;
            let attrs = made(attrs)?;
            attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            attrs.SetUINT32(&MF_SOURCE_READER_D3D11_BIND_FLAGS, D3D11_BIND_SHADER_RESOURCE.0 as u32)?;
            // Queues fewer decoded frames: 60 MB less memory for a 4K video.
            attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(STREAM, true)?;

            let native = reader.GetNativeMediaType(STREAM, 0)?;
            let packed = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let size = ((packed >> 32) as u32, packed as u32);
            let want = MFCreateMediaType()?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(STREAM, None, &want)?;

            // Begin a little way in: many clips fade in from black, which makes a poor still.
            let length = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .and_then(|v| u64::try_from(&v).ok())
                .unwrap_or(0) as i64;
            let mut video = Self {
                reader,
                ctx: device.GetImmediateContext()?,
                device: device.clone(),
                start: (length / 10).min(2 * SECOND),
                views: [None, None],
                held: None,
                copy: None,
                size,
                used: [1.0, 1.0],
                full_range: false,
                bt601: size.1 < 720,
            };
            video.read_format()?;
            if video.seek(video.start).is_err() {
                video.start = 0;
            }
            Ok(video)
        }
    }

    fn read_format(&mut self) -> Result<()> {
        unsafe {
            let now = self.reader.GetCurrentMediaType(STREAM)?;
            if let Ok(packed) = now.GetUINT64(&MF_MT_FRAME_SIZE) {
                self.size = ((packed >> 32) as u32, packed as u32);
            }
            // The decoder rounds sizes up (1080 becomes 1088); the aperture is the real picture.
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut((&raw mut area).cast(), size_of::<MFVideoArea>());
            if now.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok() && area.Area.cx > 0 {
                self.size = (area.Area.cx as u32, area.Area.cy as u32);
            }
            self.full_range =
                now.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
            if let Ok(m) = now.GetUINT32(&MF_MT_YUV_MATRIX) {
                self.bt601 = m == MFVideoTransferMatrix_BT601.0 as u32;
            }
            Ok(())
        }
    }

    fn seek(&self, to: i64) -> Result<()> {
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(to)) }
    }

    /// Decodes the next frame and returns its time, and whether the video just started over.
    /// `wanted` can turn a frame down, which skips preparing it for drawing.
    pub fn next(&mut self, wanted: impl Fn(i64) -> bool) -> Result<(i64, bool)> {
        let mut looped = false;
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            unsafe {
                self.reader.ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.read_format()?;
            }
            if let Some(sample) = sample {
                if looped || wanted(time) {
                    self.show(sample)?;
                }
                return Ok((time, looped));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if looped {
                    return Err(E_FAIL.into()); // nothing to play
                }
                looped = true;
                self.seek(0)?;
            }
        }
    }

    fn show(&mut self, sample: IMFSample) -> Result<()> {
        unsafe {
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut raw = std::ptr::null_mut();
            buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let mut texture = ID3D11Texture2D::from_raw(raw);
            let mut slice = buffer.GetSubresourceIndex()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            self.used = [self.size.0 as f32 / desc.Width as f32, self.size.1 as f32 / desc.Height as f32];
            if desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 == 0 {
                if self.copy.is_none() {
                    let desc = D3D11_TEXTURE2D_DESC {
                        ArraySize: 1,
                        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                        MiscFlags: 0,
                        ..desc
                    };
                    self.device.CreateTexture2D(&desc, None, Some(&mut self.copy))?;
                }
                let copy = made(self.copy.clone())?;
                self.ctx.CopySubresourceRegion(&copy, 0, 0, 0, 0, &texture, slice, None);
                (texture, slice) = (copy, 0);
            }
            let deep = desc.Format == DXGI_FORMAT_P010;
            let formats = if deep {
                [DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM]
            } else {
                [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM]
            };
            for (view, format) in self.views.iter_mut().zip(formats) {
                let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2DARRAY,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2DArray: D3D11_TEX2D_ARRAY_SRV {
                            MipLevels: 1,
                            FirstArraySlice: slice,
                            ArraySize: 1,
                            ..Default::default()
                        },
                    },
                };
                *view = None;
                self.device.CreateShaderResourceView(&texture, Some(&desc), Some(view))?;
            }
            self.held = Some(sample);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays 20 seconds of every video in a folder and checks that frames come in order.
    /// `DESKSPACE_VIDEOS=folder cargo test --release -p deskspace in_order -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frames_come_in_order() {
        fn videos(folder: &Path, out: &mut Vec<std::path::PathBuf>) {
            for p in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    videos(&p, out);
                } else if p.extension().is_some_and(|e| e == "mp4" || e == "webm") {
                    out.push(p);
                }
            }
        }
        let mut all = vec![];
        videos(Path::new(&std::env::var("DESKSPACE_VIDEOS").expect("set DESKSPACE_VIDEOS")), &mut all);
        assert!(!all.is_empty());
        let mut bad = 0;
        for path in all {
            let gpu = crate::gpu::Gpu::new().unwrap();
            let mut v = match Video::open(&gpu.device, &path) {
                Ok(v) => v,
                Err(e) => {
                    println!("can't open {path:?}: {e}");
                    bad += 1;
                    continue;
                }
            };
            let (mut last, mut frames, mut back, mut loops) = (i64::MIN, 0, 0, 0);
            while frames < 600 {
                let (t, looped) = v.next(|_| frames % 30 == 0).unwrap();
                loops += looped as u32;
                back += (!looped && t <= last) as u32;
                (last, frames) = (t, frames + 1);
            }
            println!("{:?} {frames} frames, {back} out of order, {loops} loops: {:?}", v.size, path.file_name().unwrap());
            bad += back;
        }
        assert_eq!(bad, 0);
    }
}
