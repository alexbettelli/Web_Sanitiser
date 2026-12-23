//! Ispezione degli URL presenti nel DOM (attributi, srcset, CSS, SVG, meta refresh).
//!
//! Gli URL vengono interpretati con la crate `url` (stesso standard dei browser)
//! e confrontati con `UrlPolicy`. Nessuna richiesta di rete viene effettuata.

use std::collections::HashSet;
use std::ops::Range;

use cssparser::{Parser, Token};
use scraper::{node::Text, ElementRef, Html, Node};
use unicode_security::{GeneralSecurityProfile, RestrictionLevel, RestrictionLevelDetection};
use url::{ParseError, Url};

use super::html::element_location;
use crate::config::{UrlAction, UrlPolicy};
use crate::report::SanitiseAction;

const HTML_NS: &str = "http://www.w3.org/1999/xhtml";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// Base fittizia per riconoscere riferimenti come `//host` o `\\host`.
const BASE: &str = "https://relative.invalid/";
/// Limite di annidamento CSS: evita di esaurire lo stack con input ostili.
const MAX_CSS_DEPTH: usize = 32;

/// Violazione di un singolo URL: azione richiesta e motivo.
type Verdict = (UrlAction, &'static str);

struct Finding {
    /// Indice dell'attributo; `None` indica il testo di un elemento `<style>`.
    attribute: Option<usize>,
    verdict: Verdict,
    original: String,
    /// Nuovo valore; `None` significa che l'attributo va eliminato.
    new_value: Option<String>,
    /// Indica se la modifica riguarda un contesto CSS (es. `style="..."`, `<style>`, SVG).
    is_css: bool,
}

fn severity(action: UrlAction) -> u8 {
    match action {
        UrlAction::Rewrite => 0,
        UrlAction::Remove => 1,
        UrlAction::Warn => 2,
        UrlAction::Reject => 3,
    }
}

fn worst(a: Option<Verdict>, b: Option<Verdict>) -> Option<Verdict> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if severity(b.0) > severity(a.0) { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// `rewrite_to` viene dalla configurazione: non deve introdurre schemi attivi.
fn safe_rewrite(policy: &UrlPolicy) -> bool {
    Url::parse(&policy.rewrite_to).map_or(true, |u| {
        !matches!(u.scheme(), "javascript" | "data" | "vbscript")
    })
}

/// Valore sostitutivo per un URL bloccato. Se `rewrite_to` non è sicuro, ripiega sulla rimozione.
fn replacement_for(verdict: Verdict, policy: &UrlPolicy) -> Option<String> {
    (verdict.0 == UrlAction::Rewrite && safe_rewrite(policy)).then(|| policy.rewrite_to.clone())
}

/// Applica la policy a un singolo URL. `None` significa che è ammesso.
fn check_url(value: &str, policy: &UrlPolicy) -> Option<Verdict> {
    // Il valore scelto dalla policy per le riscritture non va riscritto ancora,
    // purché non introduca schemi attivi.
    if value == policy.rewrite_to && safe_rewrite(policy) {
        return None;
    }
    let invalid = Some((policy.scheme_action, "invalid"));
    let (url, relative) = match Url::parse(value) {
        Ok(url) => (url, false),
        Err(ParseError::RelativeUrlWithoutBase) => {
            match Url::parse(BASE).and_then(|base| base.join(value)) {
                Ok(url) => (url, true),
                Err(_) => return invalid,
            }
        }
        Err(_) => return invalid,
    };

    let mut verdict = None;
    let allowed = |s: &String| s.eq_ignore_ascii_case(url.scheme());
    if !relative && !policy.allowed_schemes.iter().any(allowed) {
        verdict = Some((policy.scheme_action, "scheme"));
    }
    let Some(host) = url.host_str() else {
        return verdict;
    };
    if host == "relative.invalid" {
        return verdict;
    }
    if policy.malware_domains.iter().any(|d| d.matches(host)) {
        verdict = worst(verdict, Some((policy.malware_action, "malware")));
    }
    if policy.tracker_domains.iter().any(|d| d.matches(host)) {
        verdict = worst(verdict, Some((policy.tracker_action, "tracker")));
    }
    if policy.detect_homographs && is_homograph(host) {
        verdict = worst(verdict, Some((policy.homograph_action, "homograph")));
    }
    verdict
}

/// Etichette IDN con alfabeti mescolati, o confondibili per intero con ASCII.
fn is_homograph(host: &str) -> bool {
    host.split('.').any(|label| {
        let (unicode, result) = idna::domain_to_unicode(label);
        if result.is_err() {
            return true;
        }
        if unicode.is_ascii() {
            return false;
        }
        let letters: String = unicode.chars().filter(|c| c.identifier_allowed()).collect();
        letters.detect_restriction_level() > RestrictionLevel::HighlyRestrictive
            || unicode_security::skeleton(&unicode).all(|c| c.is_ascii())
    })
}

/// `srcset`: elenco di candidati `URL [descrittore]` separati da virgole.
fn check_srcset(value: &str, policy: &UrlPolicy) -> Option<(Verdict, Option<String>)> {
    let is_space = |c: char| c.is_ascii_whitespace();
    let mut rest = value;
    let mut kept = Vec::new();
    let mut verdict = None;
    loop {
        rest = rest.trim_start_matches(|c: char| is_space(c) || c == ',');
        if rest.is_empty() {
            break;
        }
        let end = rest.find(is_space).unwrap_or(rest.len());
        let (mut url, tail) = rest.split_at(end);
        let mut descriptor = "";
        if url.ends_with(',') {
            url = url.trim_end_matches(',');
            rest = tail;
        } else {
            let mut depth = 0usize;
            let comma = tail.find(|c| {
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                c == ',' && depth == 0
            });
            let end = comma.unwrap_or(tail.len());
            descriptor = tail[..end].trim_matches(is_space);
            rest = &tail[end..];
        }
        let found = check_url(url, policy);
        let url = match found {
            Some(v) => replacement_for(v, policy),
            None => Some(url.to_string()),
        };
        verdict = worst(verdict, found);
        if let Some(url) = url {
            kept.push(format!("{url} {descriptor}").trim_end().to_string());
        }
    }
    let new_value = (!kept.is_empty()).then(|| kept.join(", "));
    verdict.map(|v| (v, new_value))
}

struct CssUrl {
    range: Range<usize>,
    value: String,
    /// Token `url(...)` senza virgolette: va riscritta l'intera funzione.
    bare: bool,
}

/// Raccoglie `url()`, `@import` e le stringhe di `image-set()`.
/// Restituisce `false` se il CSS è troppo annidato per essere controllato.
fn css_urls(input: &mut Parser<'_>, depth: usize, strings: bool, out: &mut Vec<CssUrl>) -> bool {
    let mut complete = depth <= MAX_CSS_DEPTH;
    let mut import = false;
    while complete {
        let start = input.position();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            break;
        };
        let range = start.byte_index()..input.position().byte_index();
        let mut nested = None;
        match token {
            Token::WhiteSpace(_) | Token::Comment(_) => continue,
            Token::UnquotedUrl(value) => out.push(CssUrl {
                range,
                value: value.to_string(),
                bare: true,
            }),
            // URL malformato: un valore non interpretabile viene bloccato.
            Token::BadUrl(_) => out.push(CssUrl {
                range,
                value: "http://[".into(),
                bare: true,
            }),
            Token::QuotedString(value) if strings || import => out.push(CssUrl {
                range,
                value: value.to_string(),
                bare: false,
            }),
            Token::AtKeyword(ref name) if name.eq_ignore_ascii_case("import") => {
                import = true;
                continue;
            }
            Token::Function(ref name) => {
                let name = name.to_ascii_lowercase();
                nested = Some(matches!(
                    name.as_str(),
                    "url" | "src" | "image" | "image-set" | "-webkit-image-set"
                ));
            }
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                nested = Some(false);
            }
            _ => {}
        }
        import = false;
        if let Some(strings) = nested {
            let result = input.parse_nested_block(|block| {
                Ok::<_, cssparser::ParseError<()>>(css_urls(block, depth + 1, strings, out))
            });
            complete = result.unwrap_or(false);
        }
    }
    complete
}

fn check_css(css: &str, policy: &UrlPolicy) -> Option<(Verdict, Option<String>)> {
    let mut urls = Vec::new();
    if !css_urls(&mut Parser::new(css), 0, false, &mut urls) {
        // Non potendo analizzarlo per intero, non conserviamo il CSS.
        return Some(((UrlAction::Remove, "css-too-deep"), None));
    }
    let can_rewrite = safe_rewrite(policy);
    let mut result = String::new();
    let mut verdict = None;
    let mut copied = 0;
    for url in urls {
        let Some(found) = check_url(&url.value, policy) else {
            continue;
        };
        verdict = worst(verdict, Some(found));
        let new = match found.0 {
            UrlAction::Remove => "",
            _ if can_rewrite => &policy.rewrite_to,
            _ => "",
        };
        // Escape anche di `<`, per non poter chiudere l'elemento `<style>`.
        let new = new
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('<', "\\3c ")
            .replace(['\n', '\r'], "");
        result.push_str(&css[copied..url.range.start]);
        if url.bare {
            result.push_str(&format!("url(\"{new}\")"));
        } else {
            result.push_str(&format!("\"{new}\""));
        }
        copied = url.range.end;
    }
    result.push_str(&css[copied..]);
    verdict.map(|v| (v, Some(result)))
}

/// URL contenuto in `<meta http-equiv="refresh" content="0; url=...">`.
fn refresh_url(content: &str) -> Option<&str> {
    let rest = content
        .trim_start()
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let mut rest =
        rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ';' || c == ',');
    if rest.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("url")) {
        if let Some(value) = rest[3..].trim_start().strip_prefix('=') {
            rest = value.trim_start();
        }
    }
    let rest = match rest.chars().next() {
        Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next().unwrap_or(""),
        _ => rest,
    };
    (!rest.is_empty()).then_some(rest)
}

fn inspect_element(element: ElementRef<'_>, policy: &UrlPolicy) -> Vec<Finding> {
    let tag = element.value();
    let namespace: &str = &tag.name.ns;
    let name = tag.name();
    let svg = namespace == SVG_NS;
    let animates_link = svg
        && matches!(name, "set" | "animate")
        && tag
            .attr("attributeName")
            .is_some_and(|a| a.trim().to_ascii_lowercase().ends_with("href"));
    let refresh = name == "meta"
        && tag
            .attr("http-equiv")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("refresh"));

    let mut findings = Vec::new();
    for (index, (attribute, value)) in tag.attrs.iter().enumerate() {
        let value: &str = value;
        let single = |url: &str| check_url(url, policy).map(|v| (v, replacement_for(v, policy)));
        let list = |separator: char| {
            let verdict = value
                .split(separator)
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .fold(None, |acc, url| worst(acc, check_url(url, policy)));
            verdict.map(|v| (v, None))
        };
        let mut is_css = false;
        let found = match &*attribute.local {
            "href" | "src" | "action" | "formaction" | "cite" | "background" | "poster"
            | "manifest" | "codebase" | "longdesc" => single(value),
            "data" if name == "object" => single(value),
            "srcset" | "imagesrcset" => check_srcset(value, policy),
            "ping" => list(' '),
            "style" => {
                is_css = true;
                check_css(value, policy)
            }
            "fill" | "stroke" | "filter" | "mask" | "clip-path" | "cursor" | "marker-start"
            | "marker-mid" | "marker-end"
                if svg =>
            {
                is_css = true;
                check_css(value, policy)
            }
            "to" | "from" | "values" | "by" if animates_link => list(';'),
            "content" if refresh => refresh_url(value).and_then(single),
            _ => None,
        };
        if let Some((verdict, new_value)) = found {
            let local: &str = &attribute.local;
            let qualified = match &attribute.prefix {
                Some(prefix) => format!("{prefix}:{local}"),
                None => local.to_string(),
            };
            let escaped = value.replace('&', "&amp;").replace('"', "&quot;");
            findings.push(Finding {
                attribute: Some(index),
                verdict,
                original: format!("{qualified}=\"{escaped}\""),
                new_value,
                is_css,
            });
        }
    }

    if name == "style" && (namespace == HTML_NS || svg) {
        let css: String = element.text().collect();
        if let Some((verdict, new_value)) = check_css(&css, policy) {
            findings.push(Finding {
                attribute: None,
                verdict,
                original: css,
                new_value,
                is_css: true,
            });
        }
    }
    findings
}

fn action(
    element: ElementRef<'_>,
    finding: &Finding,
    kind: &str,
    replacement: String,
) -> SanitiseAction {
    let mut location = element_location(element);
    if finding.attribute.is_some() {
        if let Some((name, _)) = finding.original.split_once('=') {
            location = format!("{location}/@{name}");
        }
    }
    SanitiseAction {
        rule: format!("{kind}-url-{}", finding.verdict.1),
        location,
        original_fragment: finding.original.clone(),
        replacement,
    }
}

/// URL che impongono il rifiuto del documento. Va chiamata sul DOM originale,
/// prima che altre regole rimuovano gli elementi che li contengono.
pub(crate) fn find_rejections(document: &Html, policy: &UrlPolicy) -> Vec<SanitiseAction> {
    let mut actions = Vec::new();
    for element in document
        .tree
        .root()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        for finding in inspect_element(element, policy) {
            if finding.verdict.0 == UrlAction::Reject {
                actions.push(action(element, &finding, "reject", String::new()));
            }
        }
    }
    actions
}

enum Change {
    /// Scollega l'elemento, lasciando eventualmente un testo di avviso.
    Detach(Option<String>),
    /// Modifiche agli attributi (indice, nuovo valore) e al testo di `<style>`.
    Edit(Vec<(usize, Option<String>)>, Option<String>),
}

/// Applica le azioni `remove`, `rewrite` e `warn` agli URL del documento.
/// Il rifiuto (`reject`) è gestito prima, da `find_rejections`.
pub(crate) fn sanitise_urls(document: &mut Html, policy: &UrlPolicy) -> Vec<SanitiseAction> {
    // Fase 1: lettura. Le posizioni si riferiscono al DOM ricevuto.
    let mut actions = Vec::new();
    let mut changes = Vec::new();
    let mut detached = HashSet::new();

    for element in document
        .tree
        .root()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        if element.ancestors().any(|a| detached.contains(&a.id())) {
            continue;
        }
        let findings = inspect_element(element, policy);
        if findings.is_empty() {
            continue;
        }
        let tag = element.value();
        let name = tag.name();
        // Solo questi elementi possono essere sostituiti senza perdere la struttura della pagina.
        let replaceable = matches!(
            name,
            "a" | "area"
                | "img"
                | "image"
                | "iframe"
                | "frame"
                | "object"
                | "embed"
                | "video"
                | "audio"
                | "form"
                | "input"
                | "button"
        );
        let warning = findings.iter().find(|f| {
            // In CSS non esiste un avviso visibile: l'URL viene solo riscritto o rimosso.
            replaceable && f.verdict.0 == UrlAction::Warn && f.attribute.is_some() && !f.is_css
        });
        // Senza `src` uno script diventerebbe inline e quindi eseguibile:
        // script, meta e animazioni SVG vengono rimossi per intero.
        let whole = matches!(name, "script" | "meta" | "set" | "animate");

        if let Some(finding) = warning {
            let text = format!("[Contenuto bloccato: URL sospetto ({})]", finding.verdict.1);
            let mut entry = action(element, finding, "warn", text.clone());
            entry.original_fragment = element.html();
            actions.push(entry);
            detached.insert(element.id());
            changes.push((element.id(), Change::Detach(Some(text))));
        } else if whole {
            let mut entry = action(element, &findings[0], "remove", String::new());
            entry.original_fragment = element.html();
            actions.push(entry);
            detached.insert(element.id());
            changes.push((element.id(), Change::Detach(None)));
        } else {
            let mut attributes = Vec::new();
            let mut style = None;
            for finding in &findings {
                let kind = match finding.verdict.0 {
                    UrlAction::Rewrite if finding.new_value.is_some() => "rewrite",
                    UrlAction::Remove => "remove",
                    _ if finding.is_css && finding.new_value.is_some() => "rewrite",
                    _ => "remove",
                };
                let replacement = finding.new_value.clone().unwrap_or_default();
                actions.push(action(element, finding, kind, replacement));
                match finding.attribute {
                    Some(index) => attributes.push((index, finding.new_value.clone())),
                    None => style = Some(finding.new_value.clone().unwrap_or_default()),
                }
            }
            changes.push((element.id(), Change::Edit(attributes, style)));
        }
    }

    // Fase 2: modifica.
    for (id, change) in changes {
        let Some(mut node) = document.tree.get_mut(id) else {
            continue;
        };
        match change {
            Change::Detach(text) => {
                if let Some(text) = text {
                    node.insert_before(Node::Text(Text { text: text.into() }));
                }
                node.detach();
            }
            Change::Edit(attributes, style) => {
                if let Node::Element(element) = node.value() {
                    // Dall'indice più alto, così le rimozioni non spostano gli altri.
                    for (index, value) in attributes.into_iter().rev() {
                        match value {
                            Some(value) => element.attrs[index].1 = value.into(),
                            None => {
                                element.attrs.remove(index);
                            }
                        }
                    }
                }
                if let Some(css) = style {
                    while let Some(mut child) = node.first_child() {
                        child.detach();
                    }
                    node.append(Node::Text(Text { text: css.into() }));
                }
            }
        }
    }
    actions
}

#[cfg(test)]
mod tests;
