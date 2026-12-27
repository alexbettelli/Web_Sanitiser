use sanitiser_core::{config::Policy, sanitise, SanitiseError};

#[test]
fn sanitises_html_and_reports_each_applied_rule() {
    let input = b"<head><meta http-equiv='refresh' content='0'></head><body><button onclick='evil()'>Premi</button><script>evil()</script></body>";

    let (output, report) = sanitise(input, &Policy::default()).unwrap();
    let output = String::from_utf8(output).unwrap();

    assert!(output.contains("<button>Premi</button>"));
    assert!(!output.contains("onclick"));
    assert!(!output.contains("<script"));
    assert!(!output.contains("http-equiv=\"refresh\""));
    assert_eq!(report.actions.len(), 3);
    for rule in [
        "remove-event-handler",
        "remove-disallowed-script",
        "remove-meta-refresh",
    ] {
        assert!(report.actions.iter().any(|action| action.rule == rule));
    }
}

#[test]
fn html_rules_are_independent_and_default_to_enabled() {
    let input = b"<meta http-equiv='refresh' content='0'><button onclick='test()'>OK</button>";
    for (config, handlers, refresh) in [
        ("[scripts]", true, true),
        ("[html]\nremove_event_handlers = false", false, true),
        ("[html]\nremove_meta_refresh = false", true, false),
        (
            "[html]\nremove_event_handlers = false\nremove_meta_refresh = false",
            false,
            false,
        ),
    ] {
        let policy = Policy::from_toml(config).unwrap();
        let (output, report) = sanitise(input, &policy).unwrap();
        let html = String::from_utf8(output).unwrap();
        assert_eq!(html.contains("onclick"), !handlers);
        assert_eq!(html.contains("http-equiv=\"refresh\""), !refresh);
        assert_eq!(report.actions.len(), handlers as usize + refresh as usize);
        for (rule, enabled) in [
            ("remove-event-handler", handlers),
            ("remove-meta-refresh", refresh),
        ] {
            assert_eq!(report.actions.iter().any(|a| a.rule == rule), enabled);
        }
    }
}

#[test]
fn respects_script_policy_and_removes_handlers_on_allowed_scripts() {
    let policy = Policy::from_toml("[scripts]\nallowed_inline = ['trusted()']").unwrap();
    let input = b"<script onload='evil()'>trusted()</script><script>evil()</script>";

    let (output, report) = sanitise(input, &policy).unwrap();
    let output = String::from_utf8(output).unwrap();

    assert!(output.contains("<script>trusted()</script>"));
    assert!(!output.contains("onload"));
    assert!(!output.contains("evil()"));
    assert_eq!(report.actions.len(), 2);
}

#[test]
fn returns_empty_report_for_clean_html() {
    let (output, report) = sanitise("<p>Città</p>".as_bytes(), &Policy::default()).unwrap();

    assert!(String::from_utf8(output).unwrap().contains("<p>Città</p>"));
    assert!(report.actions.is_empty());
}

#[test]
fn returns_error_for_invalid_utf8() {
    assert!(matches!(
        sanitise(b"<p>\xff</p>", &Policy::default()),
        Err(SanitiseError::InvalidUtf8(_))
    ));
}

#[test]
fn trusted_origins_exempt_only_matching_embedded_elements() {
    let policy = Policy::from_toml("[urls]\ntrusted_origins = ['https://video.example']").unwrap();
    let input = br#"
        <iframe src="https://video.example:443/lesson" onload="test()"></iframe>
        <object data="https://video.example/file.pdf"></object>
        <iframe src="http://video.example/lesson"></iframe>
        <object data="https://video.example:8080/file.pdf"></object>
        <iframe src="https://video.example" srcdoc="inline"></iframe>
        <object data="/file.pdf"></object>"#;
    let (output, report) = sanitise(input, &policy).unwrap();
    let html = String::from_utf8(output).unwrap();
    assert_eq!(html.matches("<iframe").count(), 1);
    assert_eq!(html.matches("<object").count(), 1);
    assert!(html.contains("https://video.example:443/lesson"));
    assert!(html.contains("https://video.example/file.pdf"));
    assert!(!html.contains("onload"));
    assert_eq!(report.actions.len(), 5);
}

#[test]
fn embedded_elements_follow_independent_html_rules() {
    let input =
        b"<OBJECT data='a'><iframe srcdoc='test'></iframe></OBJECT><iframe></iframe><p>OK</p>";
    for (config, objects, frames, rules) in [
        ("", 0, 0, vec!["remove-object", "remove-iframe"]),
        (
            "[html]\nremove_objects = false",
            1,
            0,
            vec!["remove-iframe", "remove-iframe"],
        ),
        (
            "[html]\nremove_iframes = false",
            0,
            1,
            vec!["remove-object"],
        ),
        (
            "[html]\nremove_iframes = false\nremove_objects = false",
            1,
            2,
            vec!["remove-srcdoc"],
        ),
    ] {
        let policy = Policy::from_toml(config).unwrap();
        let (output, report) = sanitise(input, &policy).unwrap();
        let html = String::from_utf8(output).unwrap();
        assert!(html.contains("<p>OK</p>"));
        assert_eq!(html.matches("<object").count(), objects);
        assert_eq!(html.matches("<iframe").count(), frames);
        assert!(!html.contains("srcdoc"));
        assert_eq!(
            report
                .actions
                .iter()
                .map(|a| a.rule.as_str())
                .collect::<Vec<_>>(),
            rules
        );
    }
}

#[test]
fn removes_srcdoc_but_preserves_the_iframe_and_its_src() {
    let policy = Policy::from_toml("[html]\nremove_iframes = false").unwrap();
    let input = b"<iframe src='page.html' srcdoc='<p>Inline</p>'></iframe>";
    let (output, report) = sanitise(input, &policy).unwrap();
    let html = String::from_utf8(output).unwrap();

    assert!(html.contains(r#"<iframe src="page.html"></iframe>"#));
    assert!(!html.contains("srcdoc"));
    assert!(!html.contains("Inline"));
    assert_eq!(report.actions.len(), 1);
    let action = &report.actions[0];
    assert_eq!(action.rule, "remove-srcdoc");
    assert!(action.location.ends_with("/@srcdoc"));
    assert_eq!(action.original_fragment, r#"srcdoc="<p>Inline</p>""#);
    assert!(action.replacement.is_empty());
}
