//! `GithubFetcher` na lokalnym serwerze HTTP (bez internetu): zapas API, limit bajtów w trakcie
//! czytania, nagłówki, limit czasu.

use icewing_data::yasb::{COMMON_FILE, EN_FILE};
use icewing_update::{Endpoints, FetchError, Fetcher, GithubFetcher, MAX_FILE, USER_AGENT};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MASTER: &str = "b25222836fb66b0196b91291a386811eff0484f0";

/// Serwer: ścieżka -> (kod, treść). Zapisuje nagłówki zapytań.
fn serve(routes: Vec<(String, u16, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
            seen2.lock().unwrap().push(head);
            let (code, body) = routes
                .iter()
                .find(|(p, _, _)| *p == path)
                .map(|(_, c, b)| (*c, b.clone()))
                .unwrap_or((404, b"nie ma".to_vec()));
            let _ = write!(
                s,
                "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            for chunk in body.chunks(64 * 1024) {
                if s.write_all(chunk).is_err() {
                    break;
                }
            }
        }
    });
    (addr, seen)
}

fn endpoints(addr: &str) -> Endpoints {
    Endpoints {
        refs_url: format!("{addr}/refs"),
        api_url: format!("{addr}/api"),
        raw_base: format!("{addr}/raw"),
    }
}

fn raw_path(name: &str) -> String {
    format!("/raw/{MASTER}/coffeescripts/content/{name}")
}

#[test]
fn sha_from_refs_and_api_fallback() {
    let pkt = format!(
        "001e# service=git-upload-pack\n0000015a{MASTER} HEAD\0multi_ack\n003f{MASTER} refs/heads/master\n0000"
    );
    let (addr, seen) = serve(vec![("/refs".into(), 200, pkt.into_bytes())]);
    let f = GithubFetcher::with_endpoints(endpoints(&addr));
    assert_eq!(f.head_sha().unwrap(), MASTER);
    let heads = seen.lock().unwrap().join("\n").to_ascii_lowercase();
    assert!(
        heads.contains(&format!("user-agent: {USER_AGENT}")),
        "{heads}"
    );
    assert!(!heads.contains("authorization"), "{heads}");

    // info/refs zawodzi: zapas przez API z nagłówkiem Accept.
    let (addr, seen) = serve(vec![
        ("/refs".into(), 500, b"x".to_vec()),
        ("/api".into(), 200, format!("{MASTER}\n").into_bytes()),
    ]);
    let f = GithubFetcher::with_endpoints(endpoints(&addr));
    assert_eq!(f.head_sha().unwrap(), MASTER);
    let heads = seen.lock().unwrap().join("\n").to_ascii_lowercase();
    assert!(
        heads.contains("accept: application/vnd.github.sha"),
        "{heads}"
    );

    // Oba zawodzą: błąd, nie panika.
    let (addr, _) = serve(vec![("/api".into(), 403, b"rate limit".to_vec())]);
    let f = GithubFetcher::with_endpoints(endpoints(&addr));
    assert!(f.head_sha().is_err());
}

#[test]
fn file_limit_is_enforced_while_reading() {
    let big = vec![b'#'; MAX_FILE as usize + 1];
    let (addr, _) = serve(vec![
        (raw_path(COMMON_FILE), 200, big),
        (raw_path(EN_FILE), 200, b"# ok\n".to_vec()),
    ]);
    let f = GithubFetcher::with_endpoints(endpoints(&addr));
    assert_eq!(f.file(MASTER, EN_FILE).unwrap(), b"# ok\n");
    assert!(matches!(
        f.file(MASTER, COMMON_FILE),
        Err(FetchError::TooLarge(_))
    ));
    // Nazwa spoza listy i zły SHA są odrzucane bez zapytania.
    assert!(matches!(
        f.file(MASTER, "../LICENSE"),
        Err(FetchError::Invalid(_))
    ));
    assert!(matches!(
        f.file("abc", EN_FILE),
        Err(FetchError::Invalid(_))
    ));
}

#[test]
fn shared_time_limit() {
    let (addr, _) = serve(vec![(raw_path(EN_FILE), 200, b"# ok\n".to_vec())]);
    let mut f = GithubFetcher::with_endpoints(endpoints(&addr));
    f.set_limit(Some(Duration::ZERO));
    assert_eq!(f.file(MASTER, EN_FILE), Err(FetchError::Timeout));
    f.set_limit(Some(Duration::from_secs(10)));
    assert!(f.file(MASTER, EN_FILE).is_ok());
}
