//! Configurazione dichiarativa delle regole del core.

use url::{Host, Origin, Url};
#[derive(Default, Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub html: HtmlPolicy,
    pub scripts: ScriptPolicy,
    pub urls: UrlPolicy,
}

/// Policy dichiarativa per gli URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UrlAction {
    /// Elimina l'attributo con l'URL.
    Remove,
    /// Sostituisce l'URL con `rewrite_to`.
    Rewrite,
    /// Sostituisce l'elemento con un avviso visibile.
    Warn,
    /// Rifiuta l'intero documento.
    Reject,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UrlPolicy {
    /// Gli URL relativi non hanno schema e non sono soggetti a questa lista.
    pub allowed_schemes: Vec<String>,
    pub scheme_action: UrlAction,
    pub malware_domains: Vec<Domain>,
    pub malware_action: UrlAction,
    pub tracker_domains: Vec<Domain>,
    pub tracker_action: UrlAction,
    pub detect_homographs: bool,
    pub homograph_action: UrlAction,
    /// Eccezioni a `remove_iframes` e `remove_objects`.
    pub trusted_origins: Vec<TrustedOrigin>,
    pub rewrite_to: String,
}

impl Default for UrlPolicy {
    fn default() -> Self {
        Self {
            allowed_schemes: ["http", "https", "mailto"].map(String::from).to_vec(),
            scheme_action: UrlAction::Remove,
            malware_domains: Vec::new(),
            malware_action: UrlAction::Warn,
            tracker_domains: Vec::new(),
            tracker_action: UrlAction::Remove,
            detect_homographs: true,
            homograph_action: UrlAction::Warn,
            trusted_origins: Vec::new(),
            rewrite_to: "about:blank#blocked".into(),
        }
    }
}

/// Dominio normalizzato (minuscolo, punycode). Include i sottodomini.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct Domain(String);

impl Domain {
    pub fn matches(&self, host: &str) -> bool {
        host.trim_end_matches('.')
            .strip_suffix(&self.0)
            .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.'))
    }
}

impl TryFrom<String> for Domain {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match Host::parse(value.trim_end_matches('.')) {
            Ok(host) if !value.contains('*') => Ok(Self(host.to_string())),
            _ => Err(format!("dominio non valido: {value}")),
        }
    }
}

/// Origine HTTP/HTTPS: schema, host e porta.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct TrustedOrigin(Origin);

impl TrustedOrigin {
    pub fn matches(&self, url: &Url) -> bool {
        url.origin() == self.0
    }
}

impl TryFrom<String> for TrustedOrigin {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Url::parse(&value)
            .ok()
            .filter(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.path() == "/"
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
            .map(|url| Self(url.origin()))
            .ok_or_else(|| format!("origine non valida: {value}"))
    }
}




/// Regole applicate agli elementi e agli attributi del DOM.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HtmlPolicy {
    pub remove_event_handlers: bool,
    pub remove_meta_refresh: bool,
    pub remove_iframes: bool,
    pub remove_objects: bool,
}

// Le regole omesse nel TOML restano attive anche se manca tutta la sezione [html].
impl Default for HtmlPolicy {
    fn default() -> Self {
        Self {
            remove_event_handlers: true,
            remove_meta_refresh: true,
            remove_iframes: true,
            remove_objects: true,
        }
    }
}

impl Policy {
    /// Legge la configurazione da testo TOML, senza accedere al filesystem.
    pub fn from_toml(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }
}

/// Script HTML autorizzati. Le liste vuote rifiutano tutti gli script.
#[derive(Default, Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScriptPolicy {
    /// URL assoluti HTTP/HTTPS. Il confronto riguarda l'intero URL normalizzato,
    /// inclusi percorso e query; non vengono accettati prefissi o wildcard.
    pub allowed_sources: Vec<String>,
    /// Contenuti inline esatti, come rappresentati nel DOM dopo il parsing.
    /// Anche gli spazi fanno parte del confronto. Non sono pattern JavaScript.
    pub allowed_inline: Vec<String>,
}

impl ScriptPolicy {
    /// Verifica un riferimento esterno senza scaricarne il contenuto.
    pub fn allows_source(&self, source: &str) -> bool {
        let Some(source) = parse_http_url(source) else {
            return false;
        };

        self.allowed_sources
            .iter()
            .filter_map(|allowed| parse_http_url(allowed))
            .any(|allowed| allowed == source)
    }

    pub fn allows_inline(&self, content: &str) -> bool {
        self.allowed_inline.iter().any(|allowed| allowed == content)
    }
}

pub(crate) fn parse_http_url(value: &str) -> Option<Url> {
    // Richiediamo la forma esplicita schema://autorità: riferimenti come
    // https:app.js possono dipendere dalla base quando letti da un browser.
    value.split_once("://")?;
    let url = Url::parse(value).ok()?;

    // I riferimenti relativi richiederanno il contesto della pagina.
    // Schemi attivi come javascript: e data: non sono autorizzabili qui.
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }

    Some(url)
}

#[cfg(test)]
mod tests {
    use super::{Policy, Domain, TrustedOrigin};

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
        let policy = Policy::from_toml(include_str!("../../policy.example.toml")).unwrap();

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
            assert!(TrustedOrigin::try_from(value.to_string()).is_err(), "{value}");
        }
    }
}
