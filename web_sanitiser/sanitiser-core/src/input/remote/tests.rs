use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

use crate::policy::Policy;

use super::{
    fetch_url, fetch_with, is_public_ip, FetchResult, InputError, InputResult, RemotePolicy, Url,
};

// Ogni prova usa una porta locale assegnata dal sistema e una risposta per richiesta.
fn server(responses: &[&'static str]) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let responses = responses.to_vec();
    thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    url
}

fn run<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn fetch(url: &Url, policy: &RemotePolicy) -> InputResult<FetchResult> {
    let local = url.socket_addrs(|| None).unwrap()[0];
    run(fetch_with(url, policy, |addr| addr == local))
}

#[test]
fn downloads_bytes_and_metadata_after_redirect() {
    let url = server(&[
        "HTTP/1.1 302 Found\r\nLocation: /pagina\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<p>Caffè</p>",
    ]);
    let result = fetch(&url, &RemotePolicy::default()).unwrap();

    assert_eq!(result.body, "<p>Caffè</p>".as_bytes());
    assert_eq!(result.downloaded_bytes, result.body.len());
    assert_eq!(result.final_url, url.join("/pagina").unwrap());
    assert_eq!(result.status_code, 200);
    assert_eq!(
        result.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
}

#[test]
fn rejects_missing_wrong_or_duplicate_content_type() {
    for headers in [
        "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/html-extra\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Type: image/png\r\n\r\n",
    ] {
        let url = server(&[headers]);
        assert!(matches!(
            fetch(&url, &RemotePolicy::default()),
            Err(InputError::UnsupportedContentType { .. })
        ));
    }
}

#[test]
fn rejects_http_error_pages() {
    let url = server(&["HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n<p>Errore</p>"]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::HttpStatus {
            status_code: 404,
            ..
        })
    ));
}

#[test]
fn reports_incomplete_response_as_http_error() {
    let url = server(&["HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc"]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::Http { source, .. }) if source.is_body() || source.is_decode()
    ));
}

#[test]
fn stops_redirects_at_either_limit() {
    let redirect = "HTTP/1.1 302 Found\r\nLocation: /altro\r\nConnection: close\r\n\r\n";
    let policy = Policy::from_toml("[remote]\nmax_redirects = 0").unwrap();
    assert!(matches!(
        fetch(&server(&[redirect]), &policy.remote),
        Err(InputError::TooManyRedirects {
            limit: 0,
            count: 1,
            ..
        })
    ));

    let policy = Policy::from_toml("[remote]\nmax_requests = 2").unwrap();
    assert!(matches!(
        fetch(&server(&[redirect, redirect]), &policy.remote),
        Err(InputError::TooManyRequests { limit: 2, .. })
    ));
}

#[test]
fn rejects_unsupported_schemes_before_connecting() {
    let url = Url::parse("ftp://example.org/").unwrap();
    assert!(matches!(
        run(fetch_url(&url, &RemotePolicy::default())),
        Err(InputError::SchemeNotAllowed { .. })
    ));
}

#[test]
fn limits_bytes_without_content_length() {
    let url =
        server(&["HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\nabcd"]);
    let policy = Policy::from_toml("[remote]\nmax_response_bytes = 3").unwrap();
    assert!(matches!(
        fetch(&url, &policy.remote),
        Err(InputError::ResponseTooLarge {
            actual: 4,
            limit: 3,
            ..
        })
    ));
}

#[test]
fn accepts_xhtml_at_the_exact_byte_limit() {
    let url = server(&["HTTP/1.1 200 OK\r\nContent-Type: Application/XHTML+XML; charset=utf-8\r\nConnection: close\r\n\r\nabcd"]);
    let policy = Policy::from_toml("[remote]\nmax_response_bytes = 4").unwrap();
    assert_eq!(fetch(&url, &policy.remote).unwrap().body, b"abcd");
}

#[test]
fn public_fetch_blocks_local_addresses_and_credentials() {
    for input in [
        "http://localhost/",
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://10.0.0.1/",
        "http://169.254.169.254/",
        "https://utente:password@example.org/",
    ] {
        let url = Url::parse(input).unwrap();
        assert!(
            matches!(
                run(fetch_url(&url, &RemotePolicy::default())),
                Err(InputError::BlockedDestination { .. })
            ),
            "{input}"
        );
    }
}

#[test]
fn checks_public_and_special_ip_ranges() {
    for ip in ["8.8.8.8", "2606:4700:4700::1111"] {
        assert!(is_public_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "0.0.0.0",
        "100.64.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "192.0.2.1",
        "198.18.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "fc00::1",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "2002::1",
        "64:ff9b::1",
    ] {
        assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn checks_each_redirect_before_connecting() {
    let url = server(&[
        "HTTP/1.1 301 Moved\r\nLocation: /pagina\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nConnection: close\r\n\r\n",
    ]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::BlockedDestination { .. })
    ));

    let url = server(&["HTTP/1.1 307 Redirect\r\nLocation: file:///pagina\r\n\r\n"]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::SchemeNotAllowed { .. })
    ));
}

#[test]
fn rejects_redirect_without_location() {
    let url = server(&["HTTP/1.1 302 Found\r\nConnection: close\r\n\r\n"]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::InvalidRedirect { .. })
    ));
}

#[test]
fn times_out_when_server_never_replies() {
    // Il socket accetta la connessione ma nessuno invia la risposta.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let policy = Policy::from_toml("[remote]\ntimeout_secs = 1").unwrap();
    assert!(matches!(
        fetch(&url, &policy.remote),
        Err(InputError::Timeout { .. })
    ));
}
