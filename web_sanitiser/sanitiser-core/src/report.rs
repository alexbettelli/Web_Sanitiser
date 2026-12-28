/// Report strutturato di una singola sanitizzazione.
#[derive(Debug, Default, serde::Serialize)]
pub struct SanitiseReport {
    pub actions: Vec<SanitiseAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<DownloadInfo>,
}

/// Dati della risposta HTTP, senza conservare una copia dell'HTML originale.
#[derive(Debug, serde::Serialize)]
pub struct DownloadInfo {
    pub final_url: String,
    pub status_code: u16,
    pub content_type: Option<String>,
    pub downloaded_bytes: usize,
}

#[derive(Debug, serde::Serialize)]
pub struct SanitiseAction {
    pub rule: String,
    pub location: String,
    pub original_fragment: String,
    pub replacement: String,
}
