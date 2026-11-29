//! Cover art decoded at display size. The API's thumbnails are 900x900 (~3.1 MB decoded); keeping
//! those around to draw 48 px rows is what cost the Avalonia client ~250 MB. Decode, downscale,
//! then cache only the small RGBA buffer, keyed by (url, width).
use crate::NkError;
use lru::LruCache;
use std::sync::{Arc, Mutex};

/// Logical display sizes. Decode at `px * scale_factor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbSize {
    List = 48,
    PlayerBar = 64,
    Card = 180,
    Hero = 280,
}

impl ThumbSize {
    pub fn px(self) -> u32 {
        self as u32
    }

    pub fn decode_width(self, scale_factor: f32) -> u32 {
        ((self.px() as f32) * scale_factor.max(0.5)).round() as u32
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
}

impl Rgba {
    fn bytes(&self) -> usize {
        self.pixels.len()
    }
}

/// Decode and downscale to `width` (keeping aspect ratio). Never upscales.
pub fn decode_to_width(bytes: &[u8], width: u32) -> Result<Rgba, NkError> {
    let img = image::load_from_memory(bytes).map_err(|e| NkError::Decode(e.to_string()))?;
    let (w, h) = (img.width(), img.height());
    let rgba = if w > width && width > 0 {
        let new_h = ((h as u64 * width as u64) / w as u64).max(1) as u32;
        image::imageops::thumbnail(&img, width, new_h)
    } else {
        img.into_rgba8()
    };
    let (width, height) = rgba.dimensions();
    Ok(Rgba { width, height, pixels: Arc::from(rgba.into_raw()) })
}

/// Longest side the cover is blurred at (cheap, and the blur hides the lost detail).
const BACKDROP_BLUR_SIZE: u32 = 48;
/// Longest side of the finished backdrop. The software renderer stretches images without
/// smoothing, so the blur is smoothed back up to this size to avoid a mosaic (~256 KB).
pub const BACKDROP_SIZE: u32 = 256;

/// A heavily blurred copy of a cover for the Now Playing background.
pub fn blur_backdrop(src: &Rgba) -> Rgba {
    let Some(img) = image::RgbaImage::from_raw(src.width, src.height, src.pixels.to_vec()) else {
        return src.clone();
    };
    let longest = src.width.max(src.height).max(1);
    let fit = |side: u32, to: u32| ((side as u64 * to as u64) / longest as u64).max(1) as u32;
    let small = if longest > BACKDROP_BLUR_SIZE {
        image::imageops::thumbnail(&img, fit(src.width, BACKDROP_BLUR_SIZE), fit(src.height, BACKDROP_BLUR_SIZE))
    } else {
        img
    };
    let blurred = image::imageops::fast_blur(&small, 4.0);
    let out = image::imageops::resize(&blurred, fit(src.width, BACKDROP_SIZE), fit(src.height, BACKDROP_SIZE), image::imageops::FilterType::Triangle);
    let (width, height) = out.dimensions();
    Rgba { width, height, pixels: Arc::from(out.into_raw()) }
}

/// Thread-safe LRU bounded by total decoded bytes.
pub struct ImageCache {
    inner: Mutex<Inner>,
}

struct Inner {
    map: LruCache<(String, u32), Rgba>,
    bytes: usize,
    max_bytes: usize,
}

impl ImageCache {
    pub fn new(max_bytes: usize) -> Self {
        Self { inner: Mutex::new(Inner { map: LruCache::unbounded(), bytes: 0, max_bytes }) }
    }

    pub fn get(&self, url: &str, width: u32) -> Option<Rgba> {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.map.get(&(url.to_owned(), width)).cloned()
    }

    pub fn insert(&self, url: &str, width: u32, img: Rgba) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if img.bytes() > g.max_bytes {
            return;
        }
        let size = img.bytes();
        if let Some(old) = g.map.put((url.to_owned(), width), img) {
            g.bytes -= old.bytes();
        }
        g.bytes += size;
        while g.bytes > g.max_bytes {
            match g.map.pop_lru() {
                Some((_, evicted)) => g.bytes -= evicted.bytes(),
                None => break,
            }
        }
    }
}
