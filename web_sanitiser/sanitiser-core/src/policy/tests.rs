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
