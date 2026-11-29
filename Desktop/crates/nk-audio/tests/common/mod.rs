#![allow(dead_code)]
//! Tiny local HTTP server for audio tests.
use std::io::Cursor;
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Request, Response, Server, StatusCode};

pub const FIXTURE: &[u8] = include_bytes!("../fixtures/sine_1s.mp3");

/// Routes: /fixture.mp3 (Range-aware), /tagged.mp3 (the fixture behind a 1.5 MB ID3v2.4 tag), /norange.mp3 (ignores Range), /zeros.mp3 (4 KB of 0),
/// /slow.mp3 (fixture after 500 ms), /drop.mp3 (a from-0 request is cut off halfway, like a
/// connection dropped mid-song; later ranged requests are served normally), anything else 404. Returns the base URL.
pub fn serve() -> String {
    let server = Server::http("127.0.0.1:0").expect("bind");
    let port = server.server_addr().to_ip().expect("ip").port();
    thread::spawn(move || {
        for req in server.incoming_requests() {
            thread::spawn(move || handle(req));
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn range_start(req: &Request) -> Option<usize> {
    let h = req.headers().iter().find(|h| h.field.equiv("Range"))?;
    let v = h.value.as_str().strip_prefix("bytes=")?;
    v.split('-').next()?.parse().ok()
}

fn ranged(req: Request, body: &[u8]) {
    let total = body.len();
    let resp = match range_start(&req) {
        Some(start) if start < total => {
            let content_range = format!("bytes {start}-{}/{total}", total - 1);
            Response::from_data(body[start..].to_vec())
                .with_status_code(206)
                .with_header(Header::from_bytes("Content-Range", content_range).unwrap())
        }
        // Like real servers: a range starting at or past the end is unsatisfiable.
        Some(_) => Response::from_data(Vec::new()).with_status_code(416),
        None => Response::from_data(body.to_vec()),
    };
    let _ = req.respond(resp.with_header(Header::from_bytes("Accept-Ranges", "bytes").unwrap()));
}

fn handle(req: Request) {
    match req.url() {
        "/fixture.mp3" => ranged(req, FIXTURE),
        "/tagged.mp3" => ranged(req, &tagged()),
        "/zeros.mp3" => ranged(req, &[0u8; 4096]),
        "/norange.mp3" => {
            let _ = req.respond(Response::from_data(FIXTURE.to_vec()));
        }
        "/drop.mp3" if range_start(&req).unwrap_or(0) == 0 => {
            let total = FIXTURE.len();
            let half = FIXTURE[..total / 2].to_vec();
            let resp = Response::new(
                StatusCode(206),
                vec![
                    Header::from_bytes("Content-Range", format!("bytes 0-{}/{total}", total - 1)).unwrap(),
                    Header::from_bytes("Connection", "close").unwrap(),
                ],
                Cursor::new(half),
                Some(total), // promises the whole file, delivers half, then closes
                None,
            );
            let _ = req.respond(resp);
        }
        "/drop.mp3" => ranged(req, FIXTURE),
        "/slow.mp3" => {
            thread::sleep(Duration::from_millis(500));
            ranged(req, FIXTURE)
        }
        _ => {
            let _ = req.respond(Response::new(StatusCode(404), vec![], Cursor::new(vec![]), Some(0), None));
        }
    }
}

fn syncsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

/// The fixture behind an ID3v2.4 tag holding a 1.5 MB picture frame: more than the 1 MB the
/// format probe scans, like songs with big embedded cover art.
pub fn tagged() -> Vec<u8> {
    let picture = 1_500_000;
    let frame_len = 10 + picture;
    let mut out = b"ID3\x04\x00\x00".to_vec();
    out.extend(syncsafe(frame_len));
    out.extend(b"APIC");
    out.extend(syncsafe(picture));
    out.extend([0, 0]);
    out.resize(out.len() + picture, 0x55);
    out.extend(FIXTURE);
    out
}
