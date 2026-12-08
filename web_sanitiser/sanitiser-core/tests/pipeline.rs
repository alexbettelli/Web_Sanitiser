Ouse sanitiser_core::{config::Policy, sanitise, SanitiseError};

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
    for rule in ["remove-event-handler", "remove-disallowed-script", "remove-meta-refresh"] {
        assert!(report.actions.iter().any(|action| action.rule == rule));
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
