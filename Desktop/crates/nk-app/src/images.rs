//! Background cover loading: a small worker pool fills the shared `ImageCache` and hands decoded
//! pixels back to the caller's closure (which posts to the UI thread).
use nk_core::api::http::Client;
use nk_core::images::{decode_to_width, ImageCache, Rgba};
use nk_app::image_queue::JobQueue;
use std::sync::Arc;

/// Generation for requests no view change may drop (the player bar's cover).
pub const PINNED: u64 = u64::MAX;

type Deliver = Box<dyn FnOnce(Rgba) + Send>;

struct Job {
    generation: u64,
    url: String,
    width: u32,
    deliver: Deliver,
}

#[derive(Clone)]
pub struct ImageLoader {
    queue: Arc<JobQueue<Job>>,
}

impl ImageLoader {
    pub fn new(client: Client, cache: Arc<ImageCache>, workers: usize) -> Self {
        let queue = Arc::new(JobQueue::new());
        for n in 0..workers.max(1) {
            let queue: Arc<JobQueue<Job>> = queue.clone();
            let client = client.clone();
            let cache = cache.clone();
            let _ = std::thread::Builder::new().name(format!("nk-img-{n}")).spawn(move || loop {
                let job = queue.pop_blocking();
                if let Some(hit) = cache.get(&job.url, job.width) {
                    (job.deliver)(hit);
                    continue;
                }
                // Left the screen/list while this was queued: skip the download.
                if !queue.is_live(job.generation) {
                    continue;
                }
                // Failures just leave the placeholder in place.
                if let Ok(rgba) = client.get_bytes(&job.url).and_then(|b| decode_to_width(&b, job.width)) {
                    cache.insert(&job.url, job.width, rgba.clone());
                    (job.deliver)(rgba);
                }
            });
        }
        Self { queue }
    }

    /// Queues a cover; newer requests are served first.
    pub fn request(&self, url: String, width: u32, generation: u64, deliver: impl FnOnce(Rgba) + Send + 'static) {
        self.queue.push(Job { generation, url, width, deliver: Box::new(deliver) }, generation);
    }

    /// Drops queued requests made before `generation` (a screen or list was left).
    pub fn retire_below(&self, generation: u64) {
        self.queue.retire_below(generation);
    }
}

pub fn to_slint(r: &Rgba) -> slint::Image {
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&r.pixels, r.width, r.height);
    slint::Image::from_rgba8(buf)
}
