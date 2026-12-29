/// Report strutturato di una singola sanitizzazione.
#[derive(Debug, Default, serde::Serialize)]
pub struct SanitiseReport {
    pub actions: Vec<SanitiseAction>,
    /// Nei report dei file locali il campo remote viene omesso dal JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<DownloadInfo>,
}

/// Dati della risposta HTTP, senza conservare una copia dell'HTML originale.
#[derive(Debug, serde::Serialize)]
pub struct DownloadInfo {
    /// Destinazione dopo i redirect. La CLI conserva l'URL iniziale in input.
    pub final_url: String,
    /// Codice HTTP della risposta, indipendente dall'esito della sanitizzazione.
    pub status_code: u16,
    /// Header originale, inclusi eventuali parametri come il charset.
    pub content_type: Option<String>,
    /// Lunghezza del corpo ricevuto prima delle modifiche del motore.
    pub downloaded_bytes: usize,
}

#[derive(Debug, serde::Serialize)]
pub struct SanitiseAction {
    pub rule: String,
    pub location: String,
    pub original_fragment: String,
    pub replacement: String,
}
