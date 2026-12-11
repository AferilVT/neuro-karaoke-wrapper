# Patched dependencies

- `xattr-0.2.3`: crates.io's xattr 0.2.3 (MIT/Apache-2.0, Steven Allen) with one change in
  `src/sys/mod.rs`: `ENOATTR` is `libc::ENODATA` on Linux and Android, because libc 0.2.190+
  no longer defines `ENOATTR` there. gpui 0.2 needs it through zed-async-tar. Wired in with
  `[patch.crates-io]` in `../Cargo.toml`.
