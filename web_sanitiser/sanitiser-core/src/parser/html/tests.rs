use super::{parse_html, serialize_html};

#[test]
fn parses_html_with_implicit_closing_tags() {
    let input = b"<p onclick=\"evil()\">Primo<p>Secondo";

    let document = parse_html(input).expect("l'input deve essere UTF-8 valido");

    assert_eq!(
        document.html(),
        "<html><head></head><body><p onclick=\"evil()\">Primo</p><p>Secondo</p></body></html>"
    );
}

#[test]
fn rejects_invalid_utf8() {
    let input = b"<p>\xff</p>";

    assert!(parse_html(input).is_err());
}

#[test]
fn serializes_utf8_text_and_html_entities() {
    let input = r#"<!DOCTYPE html><p title="Città &amp; mare">Caffè &lt;caldo&gt;</p>"#;
    let document = parse_html(input.as_bytes()).expect("l'input deve essere UTF-8 valido");

    let output = serialize_html(&document);

    let expected = concat!(
        "<!DOCTYPE html><html><head></head><body>",
        "<p title=\"Città &amp; mare\">Caffè &lt;caldo&gt;</p>",
        "</body></html>"
    );
    assert_eq!(output, expected.as_bytes());
}
