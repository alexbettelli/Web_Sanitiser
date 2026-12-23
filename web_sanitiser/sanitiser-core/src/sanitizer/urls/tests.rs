use crate::config::Policy;

fn run(html: &str, config: &str) -> (String, Vec<String>) {
    let policy = Policy::from_toml(config).unwrap();
    let (output, report) = crate::sanitizer::engine::sanitise(html.as_bytes(), &policy).unwrap();
    let rules = report.actions.into_iter().map(|a| a.rule).collect();
    (String::from_utf8(output).unwrap(), rules)
}

const LISTS: &str =
    "[urls]\nmalware_domains = [\"evil.test\"]\ntracker_domains = [\"track.test\"]\n";

#[test]
fn removes_active_schemes_even_when_obfuscated() {
    for url in [
        "javascript:alert(1)",
        " JaVaScRiPt:alert(1)",
        "java&#9;script:alert(1)",
        "data:text/html,x",
        "vbscript:x",
    ] {
        let (out, rules) = run(&format!("<a href=\"{url}\">x</a>"), "");
        assert!(out.contains("<a>x</a>"), "{url}: {out}");
        assert_eq!(rules, ["remove-url-scheme"]);
    }
}

#[test]
fn keeps_benign_urls() {
    let html = "<a href=\"/a?b=1#c\">a</a><a href=\"mailto:a@b.it\">m</a>\
        <img src=\"https://münchen.de/a.png\" srcset=\"a.png 1x, b.png 2x\">\
        <a href=\"https://caffè-roma.it\">c</a><a href=\"https://日本.jp\">j</a>\
        <p style=\"background:url(a.png)\">p</p>";
    assert_eq!(run(html, LISTS).1, Vec::<String>::new());
}

#[test]
fn warns_on_malware_and_homographs() {
    for url in [
        "https://a.evil.test/x",
        "//evil.test/x",
        "\\\\evil.test\\x",
        "https://%65vil.test",
        "https://ｅvil。test",
        "https://аррӏе.com",
        "https://pаypal.com",
    ] {
        let (out, rules) = run(&format!("<a href=\"{url}\">click</a>"), LISTS);
        assert!(out.contains("Contenuto bloccato"), "{url}: {out}");
        assert!(!out.contains("<a"), "{url}: {out}");
        assert!(rules[0].starts_with("warn-url-"), "{url}: {rules:?}");
    }
}

#[test]
fn filters_srcset_and_css() {
    let (out, _) = run(
        "<img srcset=\"https://track.test/p 1x, ok.png 2x\">\
         <style>@import 'https://track.test/a.css'; a{b:\\75rl( https://track.test/i )}</style>\
         <p style=\"x:image-set('https://track.test/i' 1x)\">p</p>",
        LISTS,
    );
    assert!(out.contains("srcset=\"ok.png 2x\""), "{out}");
    assert!(!out.contains("track.test"), "{out}");
}

#[test]
fn rewrites_urls() {
    let config = format!("{LISTS}tracker_action = \"rewrite\"\n");
    let (out, rules) = run("<a href=\"https://track.test\">x</a>", &config);
    assert!(out.contains("href=\"about:blank#blocked\""), "{out}");
    assert_eq!(rules, ["rewrite-url-tracker"]);
    // Una seconda passata non deve modificare il risultato.
    assert!(run(&out, &config).1.is_empty());
}

#[test]
fn rejects_even_inside_removed_elements() {
    let config = format!("{LISTS}malware_action = \"reject\"\n");
    let (out, rules) = run("<iframe src=\"https://evil.test\"></iframe>", &config);
    assert!(out.is_empty());
    assert_eq!(rules, ["reject-url-malware"]);
}

#[test]
fn never_turns_an_external_script_into_inline() {
    let config = "[scripts]\nallowed_sources = [\"https://track.test/a.js\"]\n\
        [urls]\ntracker_domains = [\"track.test\"]\n";
    let (out, _) = run(
        "<script src=\"https://track.test/a.js\">evil()</script>",
        config,
    );
    assert!(!out.contains("script") && !out.contains("evil"), "{out}");
}

#[test]
fn covers_meta_refresh_svg_and_deep_css() {
    let off = "[html]\nremove_meta_refresh = false\n";
    let (out, _) = run(
        "<meta http-equiv=refresh content=\"0; url='javascript:x'\">",
        off,
    );
    assert!(!out.contains("javascript"), "{out}");
    let svg = "<svg><a xlink:href=\"javascript:x\"><set attributeName=\"href\" to=\"javascript:y\"/></a></svg>";
    assert!(!run(svg, "").0.contains("javascript"));
    let deep = format!("<p style=\"a:{}\">p</p>", "(".repeat(100_000));
    assert_eq!(run(&deep, "").1, ["remove-url-css-too-deep"]);
}

#[test]
fn warns_even_if_style_comes_first() {
    let html = "<a style=\"b:url(//evil.test)\" href=\"//evil.test\">x</a>";
    assert!(run(html, LISTS).0.contains("Contenuto bloccato"));
}

#[test]
fn removes_entity_encoded_schemes() {
    for url in ["jav&#9;ascript:alert(1)", "&#106;avascript:alert(1)"] {
        let (out, rules) = run(&format!("<a href=\"{url}\">x</a>"), "");
        assert!(out.contains("<a>x</a>"), "{url}: {out}");
        assert_eq!(rules, ["remove-url-scheme"]);
    }
}

#[test]
fn keeps_legitimate_cyrillic_domains() {
    assert!(run("<a href=\"https://пример.рф/\">d</a>", LISTS)
        .1
        .is_empty());
}

#[test]
fn checks_forms_ping_and_protocol_relative_urls() {
    let html = "<img src=\"//track.test/p.gif\">\
        <form action=\"\\\\cdn.evil.test/x\"><input></form>\
        <img srcset=\"ok.png 1x, https://track.test/b.png 2x\">\
        <a href=\"/x\" ping=\"/ok https://track.test/\">p</a>";
    let (out, rules) = run(html, LISTS);
    assert_eq!(rules.len(), 4, "{out}");
    assert!(
        !out.contains("track.test") && !out.contains("evil.test"),
        "{out}"
    );
}

#[test]
fn refuses_unsafe_rewrite_target() {
    for target in [
        "javascript:evil()",
        " JavaScript:evil()",
        "data:text/html,x",
        "vbscript:x",
    ] {
        let config = format!("[urls]\nscheme_action = \"rewrite\"\nrewrite_to = \"{target}\"\n");
        let html = "<a href=\"file:///x\">x</a><p style=\"b:url(file:///y)\">p</p>";
        let (out, _) = run(html, &config);
        let out = out.to_ascii_lowercase();
        assert!(
            !out.contains("script:") && !out.contains("data:"),
            "{target}: {out}"
        );
    }
}

#[test]
fn second_pass_changes_nothing() {
    let html = "<a href=\"javascript:x\">a</a><a href=\"//evil.test\">b</a>\
        <img srcset=\"https://track.test/p 1x\"><style>a{b:url(//track.test/i)}</style>";
    let (out, _) = run(html, LISTS);
    assert!(run(&out, LISTS).1.is_empty(), "{out}");
}
