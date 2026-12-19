//! What is playing in any app Windows knows about, and its buttons.

use crate::gpu::made;
use std::sync::Mutex;
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamReference},
    Win32::{
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::Result,
};

#[derive(Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Cover art as a square of BGRA pixels.
    pub art: Option<(u32, Vec<u8>)>,
}

#[derive(Clone, Copy)]
pub enum Command {
    Previous,
    Toggle,
    Next,
}

/// The session being watched. Dropping one ends its event subscriptions.
static WATCHED: Mutex<Option<(Manager, Option<Session>)>> = Mutex::new(None);

/// Calls `changed` whenever `read` would give something new.
pub fn watch(changed: impl Fn() + Send + Sync + Clone + 'static) -> Result<()> {
    let manager = Manager::RequestAsync()?.join()?;
    let follow = {
        let changed = changed.clone();
        move |m: &Manager| {
            let session = m.GetCurrentSession().ok();
            if let Some(s) = &session {
                let (a, b) = (changed.clone(), changed.clone());
                let _ = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    a();
                    Ok(())
                }));
                let _ = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    b();
                    Ok(())
                }));
            }
            *WATCHED.lock().unwrap() = Some((m.clone(), session));
            changed();
        }
    };
    follow(&manager);
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |m: windows::core::Ref<Manager>, _| {
        if let Some(m) = m.as_ref() {
            follow(m);
        }
        Ok(())
    }))?;
    Ok(())
}

pub fn unwatch() {
    *WATCHED.lock().unwrap() = None;
}

fn session() -> Option<Session> {
    WATCHED.lock().unwrap().as_ref()?.1.clone()
}

/// `art` is the size, in pixels, to make the cover.
pub fn read(art: u32) -> Option<Media> {
    let session = session()?;
    let info = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = info.Title().ok()?.to_string_lossy();
    if title.is_empty() {
        return None;
    }
    Some(Media {
        title,
        artist: info.Artist().unwrap_or_default().to_string_lossy(),
        playing: session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == Status::Playing),
        art: info.Thumbnail().and_then(|t| cover(&t, art)).ok().map(|pixels| (art, pixels)),
    })
}

fn cover(thumbnail: &IRandomAccessStreamReference, size: u32) -> Result<Vec<u8>> {
    let stream = thumbnail.OpenReadAsync()?.join()?;
    let len = stream.Size()?.min(10_000_000) as u32;
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(len)?.join()?;
    let mut bytes = vec![0u8; reader.UnconsumedBufferLength()? as usize];
    reader.ReadBytes(&mut bytes)?;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let memory = wic.CreateStream()?;
        memory.InitializeFromMemory(&bytes)?;
        let frame = wic
            .CreateDecoderFromStream(&memory, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
            .GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        // The middle square, so wide video thumbnails aren't squashed.
        let side = w.min(h).max(1);
        let square = WICRect {
            X: ((w - side.min(w)) / 2) as i32,
            Y: ((h - side.min(h)) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        let clipper = wic.CreateBitmapClipper()?;
        clipper.Initialize(&frame, &square)?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, size, size, WICBitmapInterpolationModeFant)?;
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        converter.CopyPixels(std::ptr::null(), size * 4, &mut pixels)?;
        made(Some(pixels))
    }
}

pub fn send(command: Command) {
    if let Some(s) = session() {
        let sent = match command {
            Command::Previous => s.TrySkipPreviousAsync(),
            Command::Toggle => s.TryTogglePlayPauseAsync(),
            Command::Next => s.TrySkipNextAsync(),
        };
        let _ = sent.and_then(|s| s.join());
    }
}
