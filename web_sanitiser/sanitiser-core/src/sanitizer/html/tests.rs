use scraper::Selector;

use super::{remove_disallowed_scripts, remove_event_handlers, remove_meta_refresh};
use crate::config::{Policy, ScriptPolicy};
use crate::parser::html::{parse_html, serialize_html};

#[test]
fn removes_handlers_and_preserves_elements_text_and_other_attributes() {
    let input = concat!(
        "<main><button id=\"ok\" ONCLICK=\"evil()\" onfocus=\"other()\" ",
        "data-onclick=\"keep\">Premi <b>qui</b></button>",
        "<img src=\"x.png\" onerror=\"evil()\"></main>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_event_handlers(&mut document);

    assert_eq!(actions.len(), 3);
    assert!(actions
        .iter()
        .all(|action| { action.rule == "remove-event-handler" && action.replacement.is_empty() }));

    let selector = Selector::parse("button").unwrap();
    let button = document.select(&selector).next().unwrap();
    assert_eq!(button.value().attr("onclick"), None);
    assert_eq!(button.value().attr("onfocus"), None);
    assert_eq!(button.value().attr("id"), Some("ok"));
    assert_eq!(button.value().attr("data-onclick"), Some("keep"));
    assert_eq!(button.inner_html(), "Premi <b>qui</b>");

    let selector = Selector::parse("img").unwrap();
    let image = document.select(&selector).next().unwrap();
    assert_eq!(image.value().attr("onerror"), None);
    assert_eq!(image.value().attr("src"), Some("x.png"));

    let output = serialize_html(&document);
    assert!(remove_event_handlers(&mut document).is_empty());
    assert_eq!(serialize_html(&document), output);
}

#[test]
fn reports_attribute_and_distinguishes_repeated_elements() {
    let input = concat!(
        "<div><button>Uno</button>testo<span></span><!-- commento -->",
        "<button onclick='alert(\"x\") &amp;&amp; evil()'>Due</button></div>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_event_handlers(&mut document);

    assert_eq!(actions.len(), 1);
    assert_eq!(
        actions[0].location,
        "/html[1]/body[1]/div[1]/button[2]/@onclick"
    );
    assert_eq!(
        actions[0].original_fragment,
        "onclick=\"alert(&quot;x&quot;) &amp;&amp; evil()\""
    );
}

#[test]
fn leaves_clean_document_unchanged() {
    let input = "<p class=\"text\" data-onclick=\"keep\">Città &amp; mare</p>";
    let mut document = parse_html(input.as_bytes()).unwrap();
    let before = serialize_html(&document);

    let actions = remove_event_handlers(&mut document);

    assert!(actions.is_empty());
    assert_eq!(serialize_html(&document), before);
}

#[test]
fn removes_handlers_from_svg_elements() {
    let input = b"<svg onload=\"evil()\"><circle ONCLICK=\"evil()\"></circle></svg>";
    let mut document = parse_html(input).unwrap();

    let actions = remove_event_handlers(&mut document);

    assert_eq!(actions.len(), 2);
    let selector = Selector::parse("svg, circle").unwrap();
    for element in document.select(&selector) {
        assert_eq!(element.value().attr("onload"), None);
        assert_eq!(element.value().attr("onclick"), None);
    }
}

#[test]
fn removes_all_scripts_by_default_and_reports_original_positions() {
    let input = concat!(
        "<main><SCRIPT>evil()</SCRIPT><p>Da conservare</p>",
        "<script src=\"https://cdn.example/app.js\"></script></main>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_disallowed_scripts(&mut document, &ScriptPolicy::default());

    assert_eq!(
        document.html(),
        "<html><head></head><body><main><p>Da conservare</p></main></body></html>"
    );
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].location, "/html[1]/body[1]/main[1]/script[1]");
    assert_eq!(actions[1].location, "/html[1]/body[1]/main[1]/script[2]");
    assert_eq!(actions[0].original_fragment, "<script>evil()</script>");
    assert_eq!(
        actions[1].original_fragment,
        "<script src=\"https://cdn.example/app.js\"></script>"
    );
    assert!(actions.iter().all(|action| {
        action.rule == "remove-disallowed-script" && action.replacement.is_empty()
    }));
    assert!(remove_disallowed_scripts(&mut document, &ScriptPolicy::default()).is_empty());
}

#[test]
fn keeps_external_script_allowed_by_toml_policy() {
    let policy = Policy::from_toml(include_str!("../../../../policy.example.toml")).unwrap();
    let input = concat!(
        "<script src=\"HTTPS://CDN.EXAMPLE:443/assets/app.js?v=1\" defer>",
        "</script><p>Pagina</p>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();
    let before = serialize_html(&document);

    let actions = remove_disallowed_scripts(&mut document, &policy.scripts);

    assert!(actions.is_empty());
    assert_eq!(serialize_html(&document), before);
}

#[test]
fn rejects_external_urls_that_only_resemble_an_allowed_url() {
    let policy = ScriptPolicy {
        allowed_sources: vec!["https://cdn.example/assets/app.js?v=1".to_string()],
        ..Default::default()
    };

    for source in [
        "https://cdn.example.evil.test/assets/app.js?v=1",
        "https://cdn.example@evil.test/assets/app.js?v=1",
        "https://cdn.example/assets/app.js.evil?v=1",
        "https://cdn.example/other.js?v=1",
        "https://cdn.example/assets/app.js?v=2",
        "https://cdn.example/assets/app.js?v=1&evil=true",
        "http://cdn.example/assets/app.js?v=1",
        "https://cdn.example:444/assets/app.js?v=1",
    ] {
        let input = format!("<script src=\"{source}\"></script>");
        let mut document = parse_html(input.as_bytes()).unwrap();

        let actions = remove_disallowed_scripts(&mut document, &policy);

        assert_eq!(actions.len(), 1, "URL: {source}");
        assert!(!document.html().contains("<script"), "URL: {source}");
    }
}

#[test]
fn rejects_unsupported_sources_even_when_explicitly_listed() {
    for source in [
        "",
        "/assets/app.js",
        "assets/app.js",
        "//cdn.example/app.js",
        "https:cdn.example/app.js",
        "https:/cdn.example/app.js",
        "javascript:evil()",
        "data:text/javascript,evil()",
        "file:///app.js",
        "ftp://cdn.example/app.js",
        "https://user:password@cdn.example/app.js",
        "https://[invalid/app.js",
    ] {
        let policy = ScriptPolicy {
            allowed_sources: vec![source.to_string()],
            allowed_inline: vec!["trusted()".to_string()],
        };
        let input = format!("<script src=\"{source}\">trusted()</script>");
        let mut document = parse_html(input.as_bytes()).unwrap();

        let actions = remove_disallowed_scripts(&mut document, &policy);

        assert_eq!(actions.len(), 1, "URL: {source}");
        assert!(!document.html().contains("<script"), "URL: {source}");
    }
}

#[test]
fn authorizes_only_exact_inline_content() {
    let policy = ScriptPolicy {
        allowed_inline: vec!["trusted()".to_string()],
        ..Default::default()
    };
    let input = concat!(
        "<main><script>trusted()</script>",
        "<script>trusted();evil()</script>",
        "<script> trusted()</script>",
        "<script src=\"\">trusted()</script></main>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_disallowed_scripts(&mut document, &policy);

    assert_eq!(actions.len(), 3);
    assert_eq!(
        document.html(),
        "<html><head></head><body><main><script>trusted()</script></main></body></html>"
    );
}

#[test]
fn removes_svg_and_template_scripts_with_complete_locations() {
    let policy = ScriptPolicy {
        allowed_sources: vec!["https://cdn.example/app.js".to_string()],
        allowed_inline: vec!["trusted()".to_string()],
    };
    let input = concat!(
        "<main><svg><script href=\"https://cdn.example/app.js\" ",
        "src=\"https://cdn.example/app.js\">trusted()</script></svg>",
        "<template><script>evil()</script></template></main>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_disallowed_scripts(&mut document, &policy);

    assert_eq!(actions.len(), 2);
    assert!(!document.html().contains("<script"));
    assert_eq!(
        actions[0].location,
        "/html[1]/body[1]/main[1]/svg[1]/script[1]"
    );
    assert_eq!(
        actions[1].location,
        "/html[1]/body[1]/main[1]/template[1]/script[1]"
    );
}

#[test]
fn removes_event_handlers_even_from_an_authorized_script() {
    let policy = ScriptPolicy {
        allowed_sources: vec!["https://cdn.example/app.js".to_string()],
        ..Default::default()
    };
    let input = b"<script src=\"https://cdn.example/app.js\" onload=\"evil()\"></script>";
    let mut document = parse_html(input).unwrap();

    let handler_actions = remove_event_handlers(&mut document);
    let script_actions = remove_disallowed_scripts(&mut document, &policy);

    assert_eq!(handler_actions.len(), 1);
    assert!(script_actions.is_empty());
    assert!(document.html().contains("<script src="));
    assert!(!document.html().contains("onload"));
}

#[test]
fn removes_reload_and_redirect_meta_tags_and_reports_original_positions() {
    let input = concat!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\">",
        "<meta http-equiv=\"refresh\" content=\"5\">",
        "<meta name=\"description\" content=\"Pagina di prova\">",
        "<meta http-equiv=\"refresh\" content=\"0; url=https://untrusted.example\">",
        "</head><body><p>Da conservare</p></body></html>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_meta_refresh(&mut document);

    assert_eq!(
        document.html(),
        concat!(
            "<!DOCTYPE html><html><head><meta charset=\"UTF-8\">",
            "<meta content=\"Pagina di prova\" name=\"description\">",
            "</head><body><p>Da conservare</p></body></html>"
        )
    );
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].location, "/html[1]/head[1]/meta[2]");
    assert_eq!(actions[1].location, "/html[1]/head[1]/meta[4]");
    assert_eq!(
        actions[0].original_fragment,
        "<meta content=\"5\" http-equiv=\"refresh\">"
    );
    assert_eq!(
        actions[1].original_fragment,
        "<meta content=\"0; url=https://untrusted.example\" http-equiv=\"refresh\">"
    );
    assert!(actions
        .iter()
        .all(|action| action.rule == "remove-meta-refresh" && action.replacement.is_empty()));

    // Una seconda applicazione non deve produrre ulteriori modifiche.
    let output = serialize_html(&document);
    assert!(remove_meta_refresh(&mut document).is_empty());
    assert_eq!(serialize_html(&document), output);
}

#[test]
fn recognizes_refresh_with_mixed_case_ascii_whitespace_and_html_entities() {
    for value in [
        "REFRESH",
        "ReFrEsH",
        " refresh ",
        "\trefresh\r\n",
        "r&#101;fr&#x65;sh",
    ] {
        let input = format!("<META HTTP-EQUIV=\"{value}\" content=\"0; url=/next\">");
        let mut document = parse_html(input.as_bytes()).unwrap();

        let actions = remove_meta_refresh(&mut document);

        assert_eq!(actions.len(), 1, "http-equiv: {value:?}");
        assert_eq!(document.html(), "<html><head></head><body></body></html>");
    }
}

#[test]
fn removes_refresh_even_with_missing_or_invalid_content() {
    for input in [
        "<meta http-equiv=\"refresh\">",
        "<meta http-equiv=\"refresh\" content=\"\">",
        "<meta http-equiv=\"refresh\" content=\"not a delay\">",
    ] {
        let mut document = parse_html(input.as_bytes()).unwrap();

        let actions = remove_meta_refresh(&mut document);

        assert_eq!(actions.len(), 1, "input: {input}");
        assert_eq!(document.html(), "<html><head></head><body></body></html>");
    }
}

#[test]
fn preserves_other_meta_tags_and_refresh_text_outside_meta_directives() {
    let input = concat!(
        "<head><meta charset=\"UTF-8\">",
        "<meta name=\"refresh\" content=\"0\">",
        "<meta http-equiv=\"content-type\" content=\"text/html\">",
        "<meta http-equiv=\"refreshing\" content=\"0\">",
        "<meta http-equiv=\"\" content=\"0\">",
        "<script>const example = '<meta http-equiv=\"refresh\" content=\"0\">';</script>",
        "</head><body><div http-equiv=\"refresh\">Testo</div>",
        "<!-- <meta http-equiv=\"refresh\" content=\"0\"> --></body>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();
    let before = serialize_html(&document);

    let actions = remove_meta_refresh(&mut document);

    assert!(actions.is_empty());
    assert_eq!(serialize_html(&document), before);
}

#[test]
fn removes_refresh_inside_template_and_reports_its_location() {
    let input = concat!(
        "<main><template><meta http-equiv=\"refresh\" content=\"0; url=/next\">",
        "<p>Contenuto del template</p></template></main>"
    );
    let mut document = parse_html(input.as_bytes()).unwrap();

    let actions = remove_meta_refresh(&mut document);

    assert_eq!(actions.len(), 1);
    assert_eq!(
        actions[0].location,
        "/html[1]/body[1]/main[1]/template[1]/meta[1]"
    );
    assert!(document
        .html()
        .contains("<template><p>Contenuto del template</p></template>"));
}
