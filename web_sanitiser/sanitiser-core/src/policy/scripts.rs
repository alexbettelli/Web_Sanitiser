use super::parse_http_url;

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
