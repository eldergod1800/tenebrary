//! pim-server: the sync server for pim.
//!
//! It stores only what devices already encrypted: the vault header (wrapped
//! master key), each device's append-only record log, and attachments. It
//! never sees a password, a key that decrypts data, or any content.
//!
//! ```text
//! pim-server                  serve (PIM_LISTEN, default 0.0.0.0:8080; PIM_DATA, default /data)
//!                             The browser version is served from PIM_WEB (default /web, if it's there); "off": not at all
//! pim-server invite <name>    create an account invite code (valid 7 days)
//! pim-server accounts         list accounts with their storage use
//! pim-server sign-out <name>  revoke every session of an account
//! pim-server healthcheck      exit 0 if the local server answers (for Docker)
//! pim-server snapshot         consistent copy of the database → $PIM_DATA/snapshot.db (for backups)
//! ```

use pim_server::{api, db, web};

use std::path::PathBuf;

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("PIM_DATA").unwrap_or_else(|_| "/data".into()))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("healthcheck") {
        std::process::exit(healthcheck());
    }
    let dir = data_dir();
    let store = match db::Store::open(&dir) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("pim-server: cannot open {}: {e}", dir.display());
            std::process::exit(1);
        }
    };
    let code = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] | ["serve"] => serve(store),
        ["invite", name] => match store.invite(name) {
            Ok(code) => {
                println!("Invite for account \"{name}\" (valid 7 days, use once):\n\n    {code}\n");
                println!("Enter it in Tenebrary → Settings → Sync on the first device.");
                0
            }
            Err(e) => fail(e),
        },
        ["accounts"] => match store.accounts() {
            Ok(list) => {
                if list.is_empty() {
                    println!("No accounts yet. Create one with: pim-server invite <name>");
                }
                for a in list {
                    println!("{:<24} {:>6} records  {:>6} attachments  {:>10}  last seen {}", a.name, a.records, a.blobs, human(a.bytes), a.last_seen);
                }
                0
            }
            Err(e) => fail(e),
        },
        ["snapshot"] => match store.snapshot() {
            Ok(p) => {
                println!("Wrote {}", p.display());
                0
            }
            Err(e) => fail(e),
        },
        ["sign-out", name] => match store.revoke_sessions(name) {
            Ok(n) => {
                println!("Signed out {n} session(s) of \"{name}\".");
                0
            }
            Err(e) => fail(e),
        },
        _ => {
            eprintln!("usage: pim-server [serve | invite <name> | accounts | sign-out <name> | snapshot | healthcheck]");
            2
        }
    };
    std::process::exit(code);
}

/// GET /healthz on the local listener, without needing curl in the image.
fn healthcheck() -> i32 {
    use std::io::{Read, Write};
    let listen = std::env::var("PIM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let addr = format!("127.0.0.1:{port}");
    let Ok(sock) = addr.parse() else { return 1 };
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&sock, std::time::Duration::from_secs(3)) else { return 1 };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    if s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").is_err() {
        return 1;
    }
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    if buf.starts_with("HTTP/1.1 200") { 0 } else { 1 }
}

fn fail(e: impl std::fmt::Display) -> i32 {
    eprintln!("pim-server: {e}");
    1
}

fn human(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MiB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.1} KiB", b as f64 / 1024.0),
        b => format!("{b} B"),
    }
}

fn serve(store: db::Store) -> i32 {
    let listen = std::env::var("PIM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    rt.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(&listen).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("pim-server: cannot listen on {listen}: {e}");
                return 1;
            }
        };
        eprintln!("pim-server {} listening on {listen}", env!("CARGO_PKG_VERSION"));
        let app = web::add(api::router(store), &std::env::var("PIM_WEB").unwrap_or_else(|_| "/web".into()));
        let shutdown = async {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        };
        match axum::serve(listener, app).with_graceful_shutdown(shutdown).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("pim-server: {e}");
                1
            }
        }
    })
}
