//! Configurazione dichiarativa delle regole del core.

pub mod html;
pub mod remote;
pub mod scripts;
pub mod urls;

pub use html::HtmlPolicy;
pub use remote::RemotePolicy;
pub use scripts::ScriptPolicy;
use url::Url;
pub use urls::{Domain, TrustedOrigin, UrlAction, UrlPolicy};

#[derive(Default, Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub html: HtmlPolicy,
    pub scripts: ScriptPolicy,
    pub urls: UrlPolicy,
    pub remote: RemotePolicy,
}

impl Policy {
    /// Legge la configurazione da testo TOML, senza accedere al filesystem.
    pub fn from_toml(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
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
mod tests;
