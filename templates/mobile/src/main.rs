//! Mobile app bootstrap using montrs-mobile.
//!
//! The app loads the built site from `target/site` (or `MONTRS_SITE_ROOT`)
//! through a loopback HTTP server, which keeps absolute asset paths such as
//! `/pkg/front_bg.wasm` working inside the webview. Without a build it falls
//! back to the dev server (`MONTRS_MOBILE_URL`, default `http://127.0.0.1:3000`).
//!
//! Cross-compiling needs the platform toolchain: set `MONTRS_MOBILE_TARGET` to
//! the Rust target triple (for example `aarch64-linux-android`) and have the
//! Android NDK or Xcode installed.

use std::{
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let site = PathBuf::from(
        std::env::var("MONTRS_SITE_ROOT")
            .unwrap_or_else(|_| "target/site".into()),
    );

    let url = if site.join("index.html").is_file() {
        let port = serve(site)?;
        format!("http://127.0.0.1:{port}/")
    } else {
        std::env::var("MONTRS_MOBILE_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:3000".into())
    };

    println!("MontRS mobile: opening {url}");
    montrs_mobile::run_webview_at("MontRS", &url)?;
    Ok(())
}

/// Serve `root` on an ephemeral loopback port and return that port.
fn serve(root: PathBuf) -> std::io::Result<u16> {
    let root = Arc::new(root);
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();

    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let root = Arc::clone(&root);
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf) else { return };
                let request = String::from_utf8_lossy(&buf[..n]);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let path = path.split('?').next().unwrap_or("/");
                let (status, body) = resolve(&root, path);
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: \
                     {}\r\nCache-Control: no-store\r\nConnection: \
                     close\r\n\r\n",
                    content_type(path),
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });

    Ok(port)
}

fn resolve(root: &Path, path: &str) -> (&'static str, Vec<u8>) {
    let relative = path.trim_start_matches('/');
    let relative = if relative.is_empty() {
        "index.html"
    } else {
        relative
    };
    if relative.contains("..") {
        return ("400 Bad Request", Vec::new());
    }

    let candidate = root.join(relative);
    let candidate = if candidate.is_dir() {
        candidate.join("index.html")
    } else {
        candidate
    };

    match std::fs::read(&candidate) {
        Ok(body) => ("200 OK", body),
        Err(_) => match std::fs::read(root.join("index.html")) {
            Ok(body) => ("200 OK", body),
            Err(_) => ("404 Not Found", b"not found".to_vec()),
        },
    }
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}
