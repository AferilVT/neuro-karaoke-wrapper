use nk_core::api::http::Client;
use nk_core::chat::emotes::*;
use std::time::UNIX_EPOCH;

fn fx(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/chat/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn px(img: &nk_core::images::Rgba, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    img.pixels[i..i + 4].try_into().unwrap()
}

#[test]
fn decodes_a_still_emote() {
    let e = decode_emote(&fx("still.webp"), 24, 1 << 20).unwrap();
    assert!(!e.animated);
    assert_eq!(e.frames.len(), 1);
    // Never upscaled: the 8 px fixture stays 8 px.
    assert_eq!((e.frames[0].0.width, e.frames[0].0.height), (8, 8));
    assert_eq!(px(&e.frames[0].0, 4, 4), [255, 0, 0, 255]);
}

#[test]
fn big_emotes_are_scaled_down_to_the_height() {
    let e = decode_emote(&fx("still.webp"), 4, 1 << 20).unwrap();
    assert_eq!((e.frames[0].0.width, e.frames[0].0.height), (4, 4));
}

#[test]
fn decodes_every_frame_of_an_animated_emote() {
    let e = decode_emote(&fx("anim.webp"), 24, 1 << 20).unwrap();
    assert!(e.animated);
    assert_eq!(e.frames.iter().map(|f| f.1).collect::<Vec<_>>(), vec![100, 100, 100]);
    let g = px(&e.frames[1].0, 4, 4);
    assert!(g[1] > 200 && g[0] < 50 && g[2] < 50, "{g:?}");
    assert_eq!(e.bytes(), 3 * 8 * 8 * 4);
}

#[test]
fn frames_stop_at_the_byte_budget() {
    let e = decode_emote(&fx("anim.webp"), 24, 8 * 8 * 4 * 2).unwrap();
    assert_eq!(e.frames.len(), 2);
    assert!(e.animated);
}

#[test]
fn a_tiny_budget_still_keeps_the_first_frame() {
    let e = decode_emote(&fx("anim.webp"), 24, 0).unwrap();
    assert_eq!(e.frames.len(), 1);
}

#[test]
fn garbage_is_an_error_not_a_panic() {
    assert!(decode_emote(b"<html>", 24, 1 << 20).is_err());
    assert!(decode_emote(&fx("anim.webp")[..40], 24, 1 << 20).is_err());
}

fn cache_file(name: &str) -> (std::path::PathBuf, u64) {
    let d = std::env::temp_dir().join(format!("nk-emotes-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("chat-emotes.json");
    std::fs::write(&f, fx("emotes.json")).unwrap();
    let mtime = std::fs::metadata(&f).unwrap().modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs();
    (f, mtime)
}

const NOWHERE: &str = "http://127.0.0.1:9/api/chat/emotes";

#[test]
fn fresh_cache_skips_the_network() {
    let (f, mtime) = cache_file("fresh");
    let set = load_emote_list_from(&Client::new(), NOWHERE, Some(&f), mtime + 10).unwrap();
    assert_eq!(set.all().len(), 4);
}

#[test]
fn stale_cache_is_used_when_the_fetch_fails() {
    let (f, mtime) = cache_file("stale");
    let set = load_emote_list_from(&Client::new(), NOWHERE, Some(&f), mtime + 2 * EMOTE_LIST_MAX_AGE_SECS).unwrap();
    assert_eq!(set.all().len(), 4);
}

#[test]
fn no_cache_and_no_network_is_an_error() {
    assert!(load_emote_list_from(&Client::new(), NOWHERE, None, 0).is_err());
}

#[test]
fn oversized_emote_is_refused() {
    // Wider than any emote could be; refused instead of decoded into memory.
    let img = image::RgbaImage::from_pixel(EMOTE_MAX_DIM + 1, 1, image::Rgba([1, 2, 3, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert!(decode_emote(png.get_ref(), 24, 1 << 20).is_err());
}

#[test]
fn an_emote_at_the_limit_still_decodes() {
    let img = image::RgbaImage::from_pixel(EMOTE_MAX_DIM, 1, image::Rgba([1, 2, 3, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert!(decode_emote(png.get_ref(), 24, 1 << 20).is_ok());
}
