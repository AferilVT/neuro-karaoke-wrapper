use nk_audio::decode::{remix, Resampler};

#[test] fn same_rate_is_passthrough() {
    let mut r = Resampler::new(48_000, 48_000, 2); let mut out = Vec::new();
    r.process(&[0.1, 0.2, 0.3, 0.4], &mut out); assert_eq!(out, vec![0.1, 0.2, 0.3, 0.4]); }
#[test] fn upsample_length_matches_ratio_across_chunks() {
    let mut r = Resampler::new(44_100, 48_000, 1); let mut out = Vec::new();
    for _ in 0..10 { r.process(&vec![0.5; 4410], &mut out); }  // 1 s in 10 chunks
    assert!((out.len() as i64 - 48_000).abs() <= 2, "{}", out.len());
    assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6)); }
#[test] fn downsample_keeps_channels_interleaved() {
    let mut r = Resampler::new(48_000, 24_000, 2); let mut out = Vec::new();
    let input: Vec<f32> = (0..400).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
    r.process(&input, &mut out);
    assert_eq!(out.len() % 2, 0);
    assert!(out.chunks(2).all(|f| f[0] == 1.0 && f[1] == -1.0)); }
#[test] fn mono_to_stereo_duplicates() { assert_eq!(remix(&[0.1, 0.2], 1, 2), vec![0.1, 0.1, 0.2, 0.2]); }
#[test] fn stereo_to_mono_averages() { assert_eq!(remix(&[1.0, 0.0], 2, 1), vec![0.5]); }
#[test] fn stereo_to_six_fills_front_pair() { assert_eq!(remix(&[0.1, 0.2], 2, 6), vec![0.1, 0.2, 0.0, 0.0, 0.0, 0.0]); }
