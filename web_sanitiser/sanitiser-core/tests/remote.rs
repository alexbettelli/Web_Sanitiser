//! Contratto pubblico del core, senza accesso alle funzioni private del client.
use std::error::Error;
use std::net::TcpListener;

use sanitiser_core::error::InputError;
use sanitiser_core::input::{resolve_args, Input};
use sanitiser_core::{policy::Policy, sanitise_url, SanitiseError};
use tokio::runtime::Builder;
use url::Url;

#[test]
fn blocks_loopback_before_opening_a_connection() -> Result<(), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let url = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let result = runtime.block_on(sanitise_url(&url, &Policy::default()));

    assert!(matches!(
        result,
        Err(SanitiseError::Input(InputError::BlockedDestination { .. }))
    ));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}

#[test]
fn expands_url_lists_in_place_and_preserves_duplicates() -> Result<(), Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!("url-list-{}.txt", std::process::id()));
    let mut list = std::fs::File::create_new(&path)?;
    use std::io::Write;
    writeln!(
        list,
        "# Commento\nhttps://one.test/a\n\nhttps://two.test/b\nhttps://one.test/a"
    )?;
    drop(list);

    let inputs = resolve_args(["Cargo.toml", &path.to_string_lossy(), "https://three.test/"]);
    std::fs::remove_file(path)?;
    let inputs = inputs?;
    assert!(matches!(&inputs[0], Input::File(_)));
    let names: Vec<_> = inputs.iter().map(Input::display_name).collect();
    assert_eq!(
        names,
        [
            "Cargo.toml",
            "https://one.test/a",
            "https://two.test/b",
            "https://one.test/a",
            "https://three.test/"
        ]
    );
    Ok(())
}

// Il server locale viene usato nei test interni del client. L'API pubblica
// vieta il loopback anche nei test, quindi la prova positiva richiede Internet.
#[test]
#[ignore = "richiede accesso HTTPS a example.com"]
fn sanitises_a_public_page_and_reports_the_download() -> Result<(), Box<dyn Error>> {
    let url = Url::parse("https://example.com/")?;
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let (html, report) = runtime.block_on(sanitise_url(&url, &Policy::default()))?;
    let remote = report.remote.expect("metadati del download");

    assert_eq!(remote.status_code, 200);
    assert!(remote.downloaded_bytes > 0);
    assert_eq!(
        Url::parse(&remote.final_url)?.host_str(),
        Some("example.com")
    );
    let html = String::from_utf8(html)?;
    assert!(html.contains("Example Domain"));
    assert!(!html.contains("<script"));
    Ok(())
}
