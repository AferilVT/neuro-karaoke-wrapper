use nk_core::{cache, catalog, NkError};
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nk-cache-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.join("sub").join("catalog.json")
}

#[test] fn write_then_read_roundtrips() {
    let p = tmp("rt");
    cache::write_atomic(&p, b"[1,2]").unwrap();
    assert_eq!(cache::read(&p).as_deref(), Some(&b"[1,2]"[..])); }
#[test] fn missing_file_reads_none() { assert_eq!(cache::read(&tmp("missing")), None); }
#[test] fn write_replaces_existing() {
    let p = tmp("replace");
    cache::write_atomic(&p, b"old old old").unwrap();
    cache::write_atomic(&p, b"new").unwrap();
    assert_eq!(cache::read(&p).as_deref(), Some(&b"new"[..]));
    assert!(!p.with_extension("json.tmp").exists()); }
#[test] fn corrupt_cache_is_ignored() {
    let p = tmp("corrupt");
    cache::write_atomic(&p, b"{\"trunc").unwrap();
    assert!(matches!(catalog::from_bytes(&cache::read(&p).unwrap()), Err(NkError::Parse(_)))); }
#[test] fn from_bytes_parses_fixture() {
    let c = catalog::from_bytes(include_bytes!("fixtures/setlists.json")).unwrap();
    assert_eq!(c.setlists.len(), 3); }

#[test] fn clearing_removes_only_the_given_files_and_reports_sizes() {
    let d = std::env::temp_dir().join(format!("nk-cache-clear-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (a, b, keep) = (d.join("catalog.json"), d.join("credits.json"), d.join("settings.json"));
    std::fs::write(&a, [0u8; 1000]).unwrap();
    std::fs::write(&b, [0u8; 24]).unwrap();
    std::fs::write(&keep, b"{}").unwrap();
    let files = [a.clone(), b.clone(), d.join("missing.json")];
    assert_eq!(cache::total_size(&files), 1024);
    cache::remove_all(&files).unwrap();
    assert!(!a.exists() && !b.exists());
    assert!(keep.exists(), "settings are not cache");
    assert_eq!(cache::total_size(&files), 0);
}

#[test] fn size_labels() {
    assert_eq!(cache::size_label(0), "0 KB");
    assert_eq!(cache::size_label(1024), "1 KB");
    assert_eq!(cache::size_label(3 * 1024 * 1024 + 300 * 1024), "3.3 MB");
}
