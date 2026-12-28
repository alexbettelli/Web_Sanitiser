use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

use super::{fetch_url, FetchResult, InputError, InputResult, RemotePolicy, Url};

// Ogni prova usa una porta locale assegnata dal sistema e una risposta per richiesta.
fn server(responses: &'static [&'static str]) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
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

fn fetch(url: &Url, policy: &RemotePolicy) -> InputResult<FetchResult> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(fetch_url(url, policy))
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
fn keeps_missing_content_type_and_empty_body() {
    let url = server(&["HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"]);
    let result = fetch(&url, &RemotePolicy::default()).unwrap();

    assert_eq!(result.status_code, 204);
    assert_eq!(result.content_type, None);
    assert_eq!(result.downloaded_bytes, 0);
    assert!(result.body.is_empty());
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
    let url = server(&["HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc"]);
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::Http { source, .. }) if source.is_body() || source.is_decode()
    ));
}

#[test]
fn stops_redirects_at_either_limit() {
    for setting in ["max_redirects = 0", "max_requests = 1"] {
        let url = server(&["HTTP/1.1 302 Found\r\nLocation: /altro\r\nConnection: close\r\n\r\n"]);
        let policy = crate::policy::Policy::from_toml(&format!("[remote]\n{setting}")).unwrap();
        assert!(matches!(
            fetch(&url, &policy.remote),
            Err(InputError::Http { source, .. }) if source.is_redirect()
        ));
    }
}

#[test]
fn rejects_unsupported_schemes_before_connecting() {
    let url = Url::parse("ftp://example.org/").unwrap();
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::SchemeNotAllowed { .. })
    ));
}

#[test]
fn limits_bytes_without_content_length() {
    let url = server(&["HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabcd"]);
    let policy = crate::policy::Policy::from_toml("[remote]\nmax_response_bytes = 3").unwrap();
    assert!(matches!(
        fetch(&url, &policy.remote),
        Err(InputError::ResponseTooLarge {
            actual: 4,
            limit: 3,
            ..
        })
    ));
}
