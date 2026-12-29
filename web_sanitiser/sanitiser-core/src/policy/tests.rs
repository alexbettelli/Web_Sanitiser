use super::{Domain, Policy, TrustedOrigin};

#[test]
fn omitted_configuration_denies_all_scripts() {
    for input in ["", "[scripts]"] {
        let policy = Policy::from_toml(input).unwrap();

        assert!(!policy.scripts.allows_source("https://cdn.example/app.js"));
        assert!(!policy.scripts.allows_inline("trusted()"));
    }
}

#[test]
fn loads_allow_lists_from_toml() {
    let policy = Policy::from_toml(include_str!("../../../policy.example.toml")).unwrap();

    assert!(policy
        .scripts
        .allows_source("HTTPS://CDN.EXAMPLE:443/assets/app.js?v=1"));
    assert!(policy.scripts.allows_inline("window.appReady = true;"));
    assert!(!policy.scripts.allows_inline(" window.appReady = true;"));
    assert!(!policy
        .scripts
        .allows_source("https://cdn.example/assets/app.js?v=2"));
}

#[test]
fn rejects_invalid_configuration() {
    for input in [
        "[scripts",
        "[scripts]\nallowed_sources = true",
        "[scripts]\nallow_all = true",
        "[unknown]\nvalue = true",
    ] {
        assert!(Policy::from_toml(input).is_err(), "configurazione: {input}");
    }
}

#[test]
fn remote_limits_default_to_the_example_values() {
    for input in ["", "[remote]", include_str!("../../../policy.example.toml")] {
        let remote = Policy::from_toml(input).unwrap().remote;

        assert_eq!(remote.timeout_secs.get(), 10);
        assert_eq!(remote.connect_timeout_secs.get(), 5);
        assert_eq!(remote.max_redirects, 5);
        assert_eq!(remote.max_response_bytes.get(), 10_000_000);
        assert_eq!(remote.max_requests.get(), 20);
    }
}

#[test]
fn loads_custom_remote_limits() {
    let remote = Policy::from_toml(
        "[remote]
        timeout_secs = 30
        connect_timeout_secs = 3
        max_redirects = 2
        max_response_bytes = 4096
        max_requests = 4",
    )
    .unwrap()
    .remote;

    assert_eq!(remote.timeout_secs.get(), 30);
    assert_eq!(remote.connect_timeout_secs.get(), 3);
    assert_eq!(remote.max_redirects, 2);
    assert_eq!(remote.max_response_bytes.get(), 4096);
    assert_eq!(remote.max_requests.get(), 4);
}

#[test]
fn disables_redirects_without_changing_other_limits() {
    let remote = Policy::from_toml("[remote]\nmax_redirects = 0")
        .unwrap()
        .remote;

    assert_eq!(remote.max_redirects, 0);
    assert_eq!(remote.max_requests.get(), 20);
}

#[test]
fn rejects_invalid_remote_limits() {
    for setting in [
        "timeout_secs = 0",
        "connect_timeout_secs = 0",
        "max_redirects = -1",
        "max_response_bytes = 0",
        "max_requests = 0",
        "max_requests = false",
        "unknown = 1",
    ] {
        let input = format!("[remote]\n{setting}");
        assert!(
            Policy::from_toml(&input).is_err(),
            "configurazione: {input}"
        );
    }
}

#[test]
fn matches_domain_and_subdomains_only() {
    let domain = Domain::try_from("Example.COM.".to_string()).unwrap();

    assert!(domain.matches("example.com"));
    assert!(domain.matches("a.example.com."));
    assert!(!domain.matches("badexample.com"));
    assert!(!domain.matches("example.com.evil.test"));
}

#[test]
fn rejects_invalid_entries() {
    for value in ["", "*.example.com", "https://example.com"] {
        assert!(Domain::try_from(value.to_string()).is_err(), "{value}");
    }
    for value in ["example.com", "data:,x", "https://example.com/path"] {
        assert!(
            TrustedOrigin::try_from(value.to_string()).is_err(),
            "{value}"
        );
    }
}
