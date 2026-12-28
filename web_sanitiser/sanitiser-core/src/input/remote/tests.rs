use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

use crate::policy::Policy;

use super::{
    fetch_url, fetch_with, is_public_ip, FetchResult, InputError, InputResult, RemotePolicy, Url,
};

// Attendiamo la fine degli header prima di inviare la risposta HTTP.
fn accept_request(listener: &TcpListener) -> TcpStream {
    let (stream, _) = listener.accept().unwrap();
    for line in BufReader::new(&stream).lines() {
        if line.unwrap().is_empty() {
            break;
        }
    }
    stream
}

// Ogni prova usa una porta locale assegnata dal sistema e una risposta per richiesta.
fn server(responses: &[&'static str]) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let responses = responses.to_vec();
    thread::spawn(move || {
        for response in responses {
            let mut stream = accept_request(&listener);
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
fn remote_and_local_html_follow_the_same_policy() {
    let url = server(&[
        "HTTP/1.1 302 Found\r\nLocation: /pagina\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n\
         <p onclick='vai()'>Ciao</p><script>vai()</script><img src='https://track.test/p'>",
    ]);
    let policy = Policy::from_toml("[urls]\ntracker_domains = ['track.test']").unwrap();
    let fetched = fetch(&url, &policy.remote).unwrap();
    let size = fetched.body.len();
    let (local_html, local_report) = crate::sanitise(&fetched.body, &policy).unwrap();
    let (html, report) = crate::sanitise_fetched(fetched, &policy).unwrap();

    assert_eq!(html, local_html);
    assert_eq!(report.actions.len(), 3);
    let local_json = serde_json::to_value(local_report).unwrap();
    let json = serde_json::to_value(report).unwrap();
    assert!(local_json.get("remote").is_none());
    assert_eq!(json["actions"], local_json["actions"]);
    assert_eq!(
        json["remote"]["final_url"],
        url.join("/pagina").unwrap().as_str()
    );
    assert_eq!(json["remote"]["status_code"], 200);
    assert_eq!(json["remote"]["content_type"], "text/html");
    assert_eq!(json["remote"]["downloaded_bytes"], size);
}

#[test]
fn rejected_page_keeps_download_info_without_html() {
    let url = server(&[
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n\
         <p>Ciao</p><iframe src='https://blocked.test'></iframe>",
    ]);
    let policy =
        Policy::from_toml("[urls]\nmalware_domains = ['blocked.test']\nmalware_action = 'reject'")
            .unwrap();
    let fetched = fetch(&url, &policy.remote).unwrap();
    let (html, report) = crate::sanitise_fetched(fetched, &policy).unwrap();

    assert!(html.is_empty());
    assert_eq!(report.actions[0].rule, "reject-url-malware");
    assert_eq!(report.remote.unwrap().final_url, url.as_str());
}

#[test]
fn sanitise_url_propagates_download_errors() {
    let url = Url::parse("http://127.0.0.1/").unwrap();
    assert!(matches!(
        run(crate::sanitise_url(&url, &Policy::default())),
        Err(crate::SanitiseError::Input(
            InputError::BlockedDestination { .. }
        ))
    ));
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

#[test]
fn accepts_the_last_allowed_request_and_redirect() {
    let url = server(&[
        "HTTP/1.1 308 Permanent Redirect\r\nLocation: /ok\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\n\r\nok",
    ]);
    let policy = Policy::from_toml("[remote]\nmax_requests = 2\nmax_redirects = 1").unwrap();
    let result = fetch(&url, &policy.remote).unwrap();
    assert_eq!(result.final_url.path(), "/ok");
    assert_eq!(result.body, b"ok");
}

#[test]
fn counts_bytes_across_http_chunks() {
    let url = server(&[
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nTransfer-Encoding: chunked\r\n\r\n\
         3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n",
    ]);
    let policy = Policy::from_toml("[remote]\nmax_response_bytes = 5").unwrap();
    assert!(matches!(
        fetch(&url, &policy.remote),
        Err(InputError::ResponseTooLarge {
            actual: 6,
            limit: 5,
            ..
        })
    ));
}

#[test]
fn reports_server_error_at_final_url_before_checking_mime() {
    let url = server(&[
        "HTTP/1.1 302 Found\r\nLocation: /busy\r\nConnection: close\r\n\r\n",
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nbusy",
    ]);
    let expected = url.join("/busy").unwrap();
    assert!(matches!(
        fetch(&url, &RemotePolicy::default()),
        Err(InputError::HttpStatus { status_code: 503, url }) if url == expected.as_str()
    ));
}

#[test]
fn timeout_also_covers_partial_response_body() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let policy = Policy::from_toml("[remote]\ntimeout_secs = 1").unwrap();
    let (sent, received) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut stream = accept_request(&listener);
        // Non inviare il secondo byte fino alla scadenza del timeout.
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\n\r\na")
            .unwrap();
        sent.send(()).unwrap();
        thread::sleep(std::time::Duration::from_secs(3));
    });

    let result = fetch(&url, &policy.remote);
    assert!(
        matches!(result, Err(InputError::Timeout { .. })),
        "{result:?}"
    );
    received
        .try_recv()
        .expect("il server deve aver inviato la risposta parziale");
}
