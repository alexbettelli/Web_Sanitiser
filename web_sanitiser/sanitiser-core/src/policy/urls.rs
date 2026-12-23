use url::{Host, Origin, Url};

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
    /// `javascript` e `vbscript` non sono ammessi.
    #[serde(deserialize_with = "deserialize_schemes")]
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

/// Normalizza gli schemi in minuscolo e rifiuta quelli attivi o malformati.
fn deserialize_schemes<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::{de::Error, Deserialize};

    Vec::<String>::deserialize(deserializer)?
        .into_iter()
        .map(|value| {
            let scheme = value.to_ascii_lowercase();
            let valid = scheme.starts_with(|c: char| c.is_ascii_lowercase())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            if !valid || matches!(scheme.as_str(), "javascript" | "vbscript") {
                return Err(D::Error::custom(format!("schema non consentito: {value}")));
            }
            Ok(scheme)
        })
        .collect()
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
