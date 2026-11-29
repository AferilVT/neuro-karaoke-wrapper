use nk_core::images::{decode_to_width, ImageCache, Rgba, ThumbSize};
use nk_core::NkError;
use std::io::Cursor;
use std::sync::Arc;

fn encode_test_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([10, 200, 255]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn solid(px: u32) -> Rgba {
    Rgba { width: px, height: px, pixels: Arc::from(vec![255u8; (px * px * 4) as usize]) }
}

#[test]
fn decodes_900px_jpeg_to_requested_width() {
    let r = decode_to_width(&encode_test_jpeg(900, 900), 64).unwrap();
    assert_eq!((r.width, r.height), (64, 64));
    assert_eq!(r.pixels.len(), 64 * 64 * 4);
}

#[test]
fn keeps_aspect_ratio() {
    let r = decode_to_width(&encode_test_jpeg(900, 450), 64).unwrap();
    assert_eq!((r.width, r.height), (64, 32));
}

#[test]
fn never_upscales() {
    let r = decode_to_width(&encode_test_jpeg(40, 40), 64).unwrap();
    assert_eq!(r.width, 40);
}

#[test]
fn garbage_is_decode_error() {
    assert!(matches!(decode_to_width(b"nope", 64), Err(NkError::Decode(_))));
}

#[test]
fn lru_evicts_by_bytes() {
    let c = ImageCache::new(3 * 64 * 64 * 4);
    for i in 0..4 {
        c.insert(&format!("u{i}"), 64, solid(64));
    }
    assert!(c.get("u0", 64).is_none());
    assert!(c.get("u3", 64).is_some());
}

#[test]
fn recently_used_survives_eviction() {
    let c = ImageCache::new(3 * 64 * 64 * 4);
    for i in 0..3 {
        c.insert(&format!("u{i}"), 64, solid(64));
    }
    assert!(c.get("u0", 64).is_some()); // touch u0, so u1 is now oldest
    c.insert("u3", 64, solid(64));
    assert!(c.get("u0", 64).is_some());
    assert!(c.get("u1", 64).is_none());
}

#[test]
fn same_url_different_width_are_separate() {
    let c = ImageCache::new(1 << 20);
    c.insert("u", 48, solid(48));
    assert!(c.get("u", 64).is_none());
}

#[test]
fn oversized_image_is_not_cached() {
    let c = ImageCache::new(100);
    c.insert("big", 64, solid(64));
    assert!(c.get("big", 64).is_none());
}

#[test]
fn thumb_sizes_match_plan() {
    assert_eq!(
        [ThumbSize::List.px(), ThumbSize::PlayerBar.px(), ThumbSize::Card.px(), ThumbSize::Hero.px()],
        [48, 64, 180, 280]
    );
    assert_eq!(ThumbSize::Card.decode_width(1.5), 270);
}

fn image_of(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> Rgba {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&px(x, y));
        }
    }
    Rgba { width: w, height: h, pixels: Arc::from(v) }
}

#[test]
fn backdrop_is_small_and_keeps_aspect() {
    let b = nk_core::images::blur_backdrop(&image_of(400, 200, |_, _| [9, 9, 9, 255]));
    assert_eq!((b.width, b.height), (256, 128));
    assert_eq!(b.pixels.len(), 256 * 128 * 4);
}

#[test]
fn backdrop_is_smooth_not_blocky() {
    // A blur done at a tiny size and shown big looks like a mosaic unless it is smoothed back up:
    // neighbouring pixels across the image must never jump by much.
    let b = nk_core::images::blur_backdrop(&image_of(512, 512, |x, y| if (x / 64 + y / 64) % 2 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }));
    let w = b.width as usize;
    let max_step = b.pixels.chunks(4).collect::<Vec<_>>().windows(2).enumerate()
        .filter(|(i, _)| (i + 1) % w != 0)
        .map(|(_, p)| p[0][0].abs_diff(p[1][0]))
        .max().unwrap();
    assert!(max_step <= 12, "neighbouring pixels jump by {max_step}");
}

#[test]
fn backdrop_of_uniform_colour_stays_uniform() {
    let b = nk_core::images::blur_backdrop(&image_of(120, 120, |_, _| [40, 120, 200, 255]));
    for p in b.pixels.chunks(4) {
        for (got, want) in p.iter().zip([40u8, 120, 200, 255]) {
            assert!(got.abs_diff(want) <= 1, "pixel {p:?}");
        }
    }
}

#[test]
fn backdrop_softens_a_hard_edge() {
    let b = nk_core::images::blur_backdrop(&image_of(96, 96, |x, _| if x < 48 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }));
    let (x, y) = (b.width / 2, b.height / 2);
    let r = b.pixels[((y * b.width + x) * 4) as usize];
    assert!(r > 20 && r < 235, "edge pixel was {r}");
}

#[test]
fn backdrop_of_one_pixel_is_one_colour() {
    let b = nk_core::images::blur_backdrop(&image_of(1, 1, |_, _| [1, 2, 3, 255]));
    assert_eq!((b.width, b.height), (256, 256));
    assert!(b.pixels.chunks(4).all(|p| p == [1, 2, 3, 255]));
}

#[test]
fn backdrop_of_a_tiny_cover_is_still_smoothed_up() {
    let b = nk_core::images::blur_backdrop(&image_of(20, 10, |_, _| [9, 9, 9, 255]));
    assert_eq!((b.width, b.height), (256, 128));
}

#[test]
fn backdrop_of_a_sliver_is_never_zero_wide() {
    let b = nk_core::images::blur_backdrop(&image_of(1000, 2, |_, _| [1, 2, 3, 255]));
    assert_eq!((b.width, b.height), (256, 1));
}

/// The smallest valid GIF: one pixel (some badge art is GIF, e.g. `evil.gif`).
const GIF_1X1: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x00, 0x00,
    0x00, 0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00,
    0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
];

#[test]
fn decodes_gif() {
    let img = decode_to_width(GIF_1X1, 64).unwrap();
    assert_eq!((img.width, img.height), (1, 1));
}
