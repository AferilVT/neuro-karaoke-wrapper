mod common;
use common::{serve, FIXTURE};
use nk_audio::source::HttpSource;
use std::io::{Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

#[test] fn reads_whole_file() {
    let mut s = HttpSource::open(&format!("{}/fixture.mp3", serve())).unwrap();
    let mut buf = Vec::new(); s.read_to_end(&mut buf).unwrap();
    assert_eq!(buf, FIXTURE);
    assert!(s.is_seekable());
    assert_eq!(s.byte_len(), Some(FIXTURE.len() as u64)); }
#[test] fn seek_issues_range_and_reads_tail() {
    let mut s = HttpSource::open(&format!("{}/fixture.mp3", serve())).unwrap();
    s.seek(SeekFrom::Start(1000)).unwrap();
    let mut buf = [0u8; 10]; s.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, &FIXTURE[1000..1010]);
    s.seek(SeekFrom::Start(10)).unwrap();              // backwards works too
    s.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, &FIXTURE[10..20]); }
#[test] fn server_without_range_still_seeks_forward() {
    let mut s = HttpSource::open(&format!("{}/norange.mp3", serve())).unwrap();
    assert!(!s.is_seekable());
    s.seek(SeekFrom::Start(1000)).unwrap();
    let mut buf = [0u8; 10]; s.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, &FIXTURE[1000..1010]); }
#[test] fn http_404_is_error() { assert!(HttpSource::open(&format!("{}/missing", serve())).is_err()); }
// tiny_http keeps the half-sent body open, so this covers both the 20 s per-read timeout and resume.
#[test] fn dropped_connection_resumes_from_position() {
    let mut s = HttpSource::open(&format!("{}/drop.mp3", serve())).unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).unwrap();
    assert_eq!(got.len(), FIXTURE.len());
    assert!(got == FIXTURE); }
#[test] fn seek_to_end_reads_eof_without_a_request() {
    // MP4 probing seeks to the end; asking the server for `bytes={len}-` gets a 416.
    let mut s = HttpSource::open(&format!("{}/fixture.mp3", serve())).unwrap();
    assert_eq!(s.seek(SeekFrom::End(0)).unwrap(), FIXTURE.len() as u64);
    let mut buf = [0u8; 8];
    assert_eq!(s.read(&mut buf).unwrap(), 0);
    s.seek(SeekFrom::Start(10)).unwrap();
    s.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, &FIXTURE[10..18]); }

#[test] fn reads_the_length_of_an_id3v2_tag() {
    use nk_audio::source::id3v2_len;
    let tag = |version: u8, flags: u8, size: [u8; 4]| {
        let mut h = b"ID3".to_vec();
        h.extend([version, 0, flags]);
        h.extend(size);
        h
    };
    // Size 0x00 0x75 0x22 0x3d is syncsafe: 1_921_341 bytes after the 10-byte header.
    assert_eq!(id3v2_len(&tag(4, 0, [0x00, 0x75, 0x22, 0x3d])), Some(1_921_351));
    // A v2.4 footer adds 10 more bytes.
    assert_eq!(id3v2_len(&tag(4, 0x10, [0, 0, 1, 0])), Some(10 + 128 + 10));
    assert_eq!(id3v2_len(&tag(3, 0, [0, 0, 0, 16])), Some(26));
    // Not a tag: audio data, a bad size byte, an unknown version, too short.
    assert_eq!(id3v2_len(&[0xff, 0xfb, 0x90, 0, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(id3v2_len(&tag(4, 0, [0x80, 0, 0, 0])), None);
    assert_eq!(id3v2_len(&tag(9, 0, [0, 0, 0, 0])), None);
    assert_eq!(id3v2_len(b"ID3"), None); }

#[test] fn skipping_the_tag_makes_the_audio_start_at_zero() {
    let mut s = HttpSource::open(&format!("{}/tagged.mp3", serve())).unwrap();
    s.skip_id3v2().unwrap();
    assert_eq!(symphonia::core::io::MediaSource::byte_len(&s), Some(FIXTURE.len() as u64));
    let mut head = [0u8; 4];
    s.read_exact(&mut head).unwrap();
    assert_eq!(head, FIXTURE[..4]);
    s.seek(SeekFrom::Start(100)).unwrap();
    s.read_exact(&mut head).unwrap();
    assert_eq!(head, FIXTURE[100..104]); }

#[test] fn a_file_without_a_tag_is_read_from_the_start() {
    let mut s = HttpSource::open(&format!("{}/zeros.mp3", serve())).unwrap();
    s.skip_id3v2().unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    assert_eq!(all, vec![0u8; 4096]); }

#[test] fn a_small_tag_is_skipped_too() {
    // The fixture itself opens with a 45-byte ID3v2.4 tag.
    let tag = nk_audio::source::id3v2_len(FIXTURE).unwrap() as usize;
    let mut s = HttpSource::open(&format!("{}/fixture.mp3", serve())).unwrap();
    s.skip_id3v2().unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    assert_eq!(all, FIXTURE[tag..]); }
