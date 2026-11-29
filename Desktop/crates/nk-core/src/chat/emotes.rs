//! The chat's emote list (cached on disk for a day) and emote images (still or animated WebP).
use super::{EmoteSet, EMOTES_URL};
use crate::api::http::Client;
use crate::images::Rgba;
use crate::{cache, NkError};
use image::{AnimationDecoder, DynamicImage, RgbaImage};
use std::io::Cursor;
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const EMOTE_LIST_MAX_AGE_SECS: u64 = 86_400;
const MIN_DELAY_MS: u32 = 20;
/// Largest width or height an emote image may have (7TV emotes are at most 512 px); anything
/// bigger is refused before it is decoded.
pub const EMOTE_MAX_DIM: u32 = 1024;

fn parse(bytes: &[u8]) -> Option<EmoteSet> {
    let v = serde_json::from_slice(bytes).ok()?;
    Some(EmoteSet::parse(&v)).filter(|s| !s.is_empty())
}

fn age_secs(path: &Path, now_secs: u64) -> Option<u64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(now_secs.saturating_sub(m))
}

pub fn load_emote_list(client: &Client, cache: Option<&Path>, now_secs: u64) -> Result<EmoteSet, NkError> {
    load_emote_list_from(client, EMOTES_URL, cache, now_secs)
}

/// A cache younger than a day is used as is. Otherwise fetch and rewrite it; if the fetch
/// fails, any cache (however old) beats nothing.
pub fn load_emote_list_from(client: &Client, url: &str, cache: Option<&Path>, now_secs: u64) -> Result<EmoteSet, NkError> {
    let cached = cache.and_then(|p| cache::read(p).map(|b| (p, b)));
    if let Some((p, bytes)) = &cached {
        if age_secs(p, now_secs).is_some_and(|a| a < EMOTE_LIST_MAX_AGE_SECS) {
            if let Some(set) = parse(bytes) {
                return Ok(set);
            }
        }
    }
    let fetched = client.get_bytes(url).and_then(|b| parse(&b).map(|s| (b, s)).ok_or_else(|| NkError::Parse("emote list".into())));
    match fetched {
        Ok((bytes, set)) => {
            if let Some(p) = cache {
                let _ = cache::write_atomic(p, &bytes);
            }
            Ok(set)
        }
        Err(e) => cached.and_then(|(_, b)| parse(&b)).ok_or(e),
    }
}

pub struct EmoteFrames {
    /// Each frame with its delay in ms.
    pub frames: Vec<(Rgba, u32)>,
    pub animated: bool,
}

impl EmoteFrames {
    pub fn bytes(&self) -> usize {
        self.frames.iter().map(|(f, _)| f.pixels.len()).sum()
    }
}

/// Scaled down (never up) to `height_px`, keeping the aspect ratio.
fn fit(img: RgbaImage, height_px: u32) -> Rgba {
    let img = if img.height() > height_px && height_px > 0 {
        let w = ((img.width() as u64 * height_px as u64) / img.height() as u64).max(1) as u32;
        image::imageops::thumbnail(&img, w, height_px)
    } else {
        img
    };
    Rgba { width: img.width(), height: img.height(), pixels: img.into_raw().into() }
}

/// Decodes a still or animated emote. Frames past `max_frame_bytes` are dropped, but the first
/// frame is always kept.
pub fn decode_emote(bytes: &[u8], height_px: u32, max_frame_bytes: usize) -> Result<EmoteFrames, NkError> {
    let err = |e: image::ImageError| NkError::Decode(e.to_string());
    let too_big = |(w, h): (u32, u32)| w > EMOTE_MAX_DIM || h > EMOTE_MAX_DIM;
    let refuse = || NkError::Decode(format!("emote larger than {EMOTE_MAX_DIM} px"));
    if let Ok(dec) = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)) {
        if dec.has_animation() {
            if too_big(image::ImageDecoder::dimensions(&dec)) {
                return Err(refuse());
            }
            let mut out = EmoteFrames { frames: Vec::new(), animated: true };
            let mut used = 0usize;
            let mut frames = dec.into_frames();
            loop {
                // Frames all fit to the same size, so stop before decoding one with no room.
                if out.frames.last().is_some_and(|(f, _)| used + f.pixels.len() > max_frame_bytes) {
                    break;
                }
                let frame = match frames.next() {
                    Some(Ok(f)) => f,
                    Some(Err(e)) if out.frames.is_empty() => return Err(err(e)),
                    Some(Err(_)) | None => break,
                };
                let (n, d) = frame.delay().numer_denom_ms();
                let delay = if d == 0 { 100 } else { (n / d).max(MIN_DELAY_MS) };
                let img = fit(frame.into_buffer(), height_px);
                used += img.pixels.len();
                out.frames.push((img, delay));
            }
            return Ok(out);
        }
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| NkError::Decode(e.to_string()))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(EMOTE_MAX_DIM);
    limits.max_image_height = Some(EMOTE_MAX_DIM);
    reader.limits(limits);
    let img: DynamicImage = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => refuse(),
        e => err(e),
    })?;
    Ok(EmoteFrames { frames: vec![(fit(img.into_rgba8(), height_px), 0)], animated: false })
}
