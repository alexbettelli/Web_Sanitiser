use std::io::{self, BufReader, Cursor};

use super::parse_url_list;

#[test]
fn recognizes_urls_comments_and_whitespace() -> io::Result<()> {
    let input =
        " # commento\r\n\n\u{2003}HTTPS://example.com/uno\u{2003}\r\nhttps://example.org/due";
    let urls = parse_url_list(input.as_bytes())?.expect("lista valida");

    assert_eq!(urls.len(), 2);
    assert_eq!(urls[0].as_str(), "https://example.com/uno");
    assert_eq!(urls[1].as_str(), "https://example.org/due");
    Ok(())
}

#[test]
fn rejects_empty_mixed_and_non_utf8_lists() -> io::Result<()> {
    let inputs: &[&[u8]] = &[
        b"",
        b"# solo commenti\n",
        b"https://example.com\n<p>Testo</p>",
        b"ftp://example.com/file",
        b"https://example.com\n\xff",
    ];
    for input in inputs {
        assert!(parse_url_list(*input)?.is_none());
    }
    Ok(())
}

#[test]
fn stops_reading_multiline_html_after_the_first_line() -> io::Result<()> {
    let html = "<html>\n".repeat(128 * 1024);
    let mut reader = BufReader::with_capacity(32, Cursor::new(html));

    assert!(parse_url_list(&mut reader)?.is_none());
    assert_eq!(reader.get_ref().position(), 32);
    Ok(())
}
