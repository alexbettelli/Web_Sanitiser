use std::num::{NonZeroU64, NonZeroUsize};

/// Limiti per il download di un documento remoto.
/// Serde rifiuta i valori negativi e, per i campi NonZero, anche lo zero.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemotePolicy {
    /// Tempo totale disponibile, inclusa la connessione.
    pub timeout_secs: NonZeroU64,
    pub connect_timeout_secs: NonZeroU64,
    /// Zero impedisce di seguire i reindirizzamenti.
    pub max_redirects: usize,
    pub max_response_bytes: NonZeroU64,
    /// Comprende la richiesta iniziale e quelle dovute ai reindirizzamenti.
    pub max_requests: NonZeroUsize,
}

impl Default for RemotePolicy {
    fn default() -> Self {
        Self {
            timeout_secs: NonZeroU64::new(10).unwrap(),
            connect_timeout_secs: NonZeroU64::new(5).unwrap(),
            max_redirects: 5,
            max_response_bytes: NonZeroU64::new(10_000_000).unwrap(),
            max_requests: NonZeroUsize::new(20).unwrap(),
        }
    }
}
