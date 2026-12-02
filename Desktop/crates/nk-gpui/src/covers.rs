use gpui::RenderImage;
use nk_core::api::http::Client;
use nk_core::chat::emotes::decode_emote;
use nk_core::images::{blur_backdrop, decode_to_width, ImageCache, Rgba};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

const MAX_RENDER_IMAGES: usize = 450;
const MAX_ANIM_EMOTES: usize = 96;
const EMOTE_MAX_BYTES: usize = 512 * 1024;
const RAW_CACHE_BYTES: usize = 16 * 1024 * 1024;
const WORKER_COUNT: usize = 4;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum CoverStyle {
    Normal,
    BackdropBlur,
    BadgeBlur,
    EmoteAnim,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct CoverKey {
    pub url: String,
    pub width: u32,
    pub style: CoverStyle,
}

pub enum LoadedImage {
    Still(Arc<RenderImage>),
    Anim { frames: Vec<(Arc<RenderImage>, u32)>, total_ms: u64 },
}

pub struct CoverLoaded {
    pub key: CoverKey,
    pub image: Option<LoadedImage>,
}

struct QueueState {
    jobs: VecDeque<CoverKey>,
    closed: bool,
}

pub struct CoverLoader {
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    rx: Receiver<CoverLoaded>,
    in_flight: HashSet<CoverKey>,
    failed: HashSet<CoverKey>,
    cache: HashMap<CoverKey, Arc<RenderImage>>,
    order: VecDeque<CoverKey>,
    anim_cache: HashMap<CoverKey, (Vec<(Arc<RenderImage>, u32)>, u64)>,
    anim_order: VecDeque<CoverKey>,
    anim_epoch: Instant,
}

impl CoverLoader {
    pub fn new(client: Client) -> Self {
        let raw_cache = Arc::new(ImageCache::new(RAW_CACHE_BYTES));
        let queue = Arc::new((Mutex::new(QueueState { jobs: VecDeque::new(), closed: false }), Condvar::new()));
        let (tx, rx): (Sender<CoverLoaded>, Receiver<CoverLoaded>) = mpsc::channel();

        for i in 0..WORKER_COUNT {
            let client = client.clone();
            let raw_cache = raw_cache.clone();
            let queue = queue.clone();
            let tx = tx.clone();
            let _ = std::thread::Builder::new().name(format!("nk-gpui-img-{i}")).spawn(move || {
                worker_loop(client, raw_cache, queue, tx);
            });
        }

        Self {
            queue,
            rx,
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            cache: HashMap::new(),
            order: VecDeque::new(),
            anim_cache: HashMap::new(),
            anim_order: VecDeque::new(),
            anim_epoch: Instant::now(),
        }
    }

    pub fn get_or_request(&mut self, url: &str, width: u32, blurred: bool) -> Option<Arc<RenderImage>> {
        let style = if blurred { CoverStyle::BackdropBlur } else { CoverStyle::Normal };
        self.get_or_request_styled(url, width, style)
    }

    pub fn get_or_request_badge(&mut self, url: &str, width: u32, locked: bool) -> Option<Arc<RenderImage>> {
        let style = if locked { CoverStyle::BadgeBlur } else { CoverStyle::Normal };
        self.get_or_request_styled(url, width, style)
    }

    /// Fetch/render a chat emote (supports animated WebP/GIF frames + static images).
    pub fn get_or_request_emote(&mut self, url: &str, height_px: u32) -> Option<Arc<RenderImage>> {
        if url.is_empty() {
            return None;
        }
        let key = CoverKey { url: url.to_owned(), width: height_px, style: CoverStyle::EmoteAnim };
        if let Some((frames, total_ms)) = self.anim_cache.get(&key) {
            if frames.is_empty() {
                return None;
            }
            if frames.len() == 1 || *total_ms == 0 {
                return Some(frames[0].0.clone());
            }
            let elapsed = (self.anim_epoch.elapsed().as_millis() as u64) % *total_ms;
            let mut acc = 0u64;
            for (im, delay) in frames {
                acc += (*delay).max(20) as u64;
                if elapsed < acc {
                    return Some(im.clone());
                }
            }
            return Some(frames[0].0.clone());
        }
        if let Some(img) = self.cache.get(&key) {
            return Some(img.clone());
        }
        self.enqueue(key);
        None
    }

    pub fn has_animated_emotes(&self) -> bool {
        !self.anim_cache.is_empty()
    }

    fn get_or_request_styled(&mut self, url: &str, width: u32, style: CoverStyle) -> Option<Arc<RenderImage>> {
        if url.is_empty() {
            return None;
        }
        let key = CoverKey { url: url.to_owned(), width, style };
        if let Some(img) = self.cache.get(&key) {
            return Some(img.clone());
        }
        self.enqueue(key);
        None
    }

    fn enqueue(&mut self, key: CoverKey) {
        if self.in_flight.contains(&key) || self.failed.contains(&key) {
            return;
        }
        self.in_flight.insert(key.clone());
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            if q.jobs.len() > 110 {
                if let Some(dropped) = q.jobs.pop_back() {
                    self.in_flight.remove(&dropped);
                }
            }
            q.jobs.push_front(key);
            cv.notify_one();
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.rx.try_recv() {
            self.in_flight.remove(&done.key);
            match done.image {
                Some(LoadedImage::Still(img)) => {
                    self.insert_cached(done.key, img);
                    changed = true;
                }
                Some(LoadedImage::Anim { frames, total_ms }) => {
                    self.insert_anim(done.key, frames, total_ms);
                    changed = true;
                }
                None => {
                    self.failed.insert(done.key);
                }
            }
        }
        changed
    }

    fn insert_cached(&mut self, key: CoverKey, img: Arc<RenderImage>) {
        if !self.cache.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.cache.insert(key, img);
        while self.cache.len() > MAX_RENDER_IMAGES {
            if let Some(oldest) = self.order.pop_front() {
                self.cache.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn insert_anim(&mut self, key: CoverKey, frames: Vec<(Arc<RenderImage>, u32)>, total_ms: u64) {
        if !self.anim_cache.contains_key(&key) {
            self.anim_order.push_back(key.clone());
        }
        self.anim_cache.insert(key, (frames, total_ms));
        while self.anim_cache.len() > MAX_ANIM_EMOTES {
            if let Some(oldest) = self.anim_order.pop_front() {
                self.anim_cache.remove(&oldest);
            } else {
                break;
            }
        }
    }
}

impl Drop for CoverLoader {
    fn drop(&mut self) {
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.closed = true;
            cv.notify_all();
        }
    }
}

fn worker_loop(
    client: Client,
    raw_cache: Arc<ImageCache>,
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    tx: Sender<CoverLoaded>,
) {
    let (lock, cv) = &*queue;
    loop {
        let key = {
            let mut q = match lock.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            while q.jobs.is_empty() && !q.closed {
                q = match cv.wait(q) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if q.closed {
                return;
            }
            match q.jobs.pop_front() {
                Some(k) => k,
                None => continue,
            }
        };

        let image = if key.style == CoverStyle::EmoteAnim {
            client.get_bytes(&key.url).ok().and_then(|bytes| {
                let ef = decode_emote(&bytes, key.width, EMOTE_MAX_BYTES).ok()?;
                if ef.animated && ef.frames.len() > 1 {
                    let mut total_ms = 0u64;
                    let mut out = Vec::with_capacity(ef.frames.len());
                    for (rgba, delay) in &ef.frames {
                        let d = (*delay).max(20);
                        total_ms += d as u64;
                        out.push((rgba_to_render_image(rgba), d));
                    }
                    Some(LoadedImage::Anim { frames: out, total_ms })
                } else {
                    ef.frames.first().map(|(rgba, _)| LoadedImage::Still(rgba_to_render_image(rgba)))
                }
            })
        } else {
            let rgba = if let Some(hit) = raw_cache.get(&key.url, key.width) {
                Some(hit)
            } else {
                client.get_bytes(&key.url).ok().and_then(|bytes| {
                    let decoded = decode_to_width(&bytes, key.width).ok()?;
                    raw_cache.insert(&key.url, key.width, decoded.clone());
                    Some(decoded)
                })
            };

            rgba.map(|r| {
                let final_rgba = match key.style {
                    CoverStyle::Normal | CoverStyle::EmoteAnim => r,
                    CoverStyle::BackdropBlur => blur_backdrop(&r),
                    CoverStyle::BadgeBlur => blur_badge(&r),
                };
                LoadedImage::Still(rgba_to_render_image(&final_rgba))
            })
        };

        let _ = tx.send(CoverLoaded { key, image });
    }
}

/// Soft blur for locked Profile badge icons (matches PR #33's `backdrop-blur: 6px`).
fn blur_badge(src: &Rgba) -> Rgba {
    let Some(img) = image::RgbaImage::from_raw(src.width, src.height, src.pixels.to_vec()) else {
        return src.clone();
    };
    let sigma = (src.width.max(src.height) as f32 * 0.065).clamp(2.5, 6.0);
    let blurred = image::imageops::fast_blur(&img, sigma);
    let (width, height) = blurred.dimensions();
    Rgba { width, height, pixels: Arc::from(blurred.into_raw()) }
}

pub fn rgba_to_render_image(src: &Rgba) -> Arc<RenderImage> {
    let mut bgra = src.pixels.to_vec();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(src.width, src.height, bgra).expect("valid RGBA dimensions");
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]))
}
