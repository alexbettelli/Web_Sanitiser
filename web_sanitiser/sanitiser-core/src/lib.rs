//! sanitiser-core
//!
//! Engine di sanitizzazione: non conosce terminale, argv o stdout.
//! Espone solo API pubbliche: input -> (output sanitizzato, report).

pub mod policy;
// Mantiene validi gli import esistenti di sanitiser_core::config.
pub use policy as config;
pub mod error;
pub mod input;
pub mod parser;
pub mod report;
pub mod sanitizer;

pub use error::SanitiseError;
pub use report::SanitiseReport;

/// Sanitizza byte HTML UTF-8 e restituisce i byte risultanti e le azioni svolte.
/// La lettura e il salvataggio dei file sono responsabilità del chiamante.
pub fn sanitise(
    input: &[u8],
    policy: &policy::Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    sanitizer::engine::sanitise(input, policy)
}

/// Scarica una pagina HTTP o HTTPS e applica le stesse regole di [`sanitise`].
/// In caso di rifiuto l'HTML è vuoto e il report conserva i dati del download.
pub async fn sanitise_url(
    url: &url::Url,
    policy: &policy::Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    // Un errore di rete o di formato interrompe la lettura prima del parsing.
    // Solo un documento arrivato al motore può generare un report di rifiuto.
    let fetched = input::fetch_url(url, &policy.remote).await?;
    sanitise_fetched(fetched, policy)
}

fn sanitise_fetched(
    fetched: input::FetchResult,
    policy: &policy::Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    // Prestiamo il corpo al motore locale senza copiarlo. Anche quando una
    // regola impone reject, il report può ancora descrivere il download.
    let (html, mut report) = sanitise(&fetched.body, policy)?;
    report.remote = Some(report::DownloadInfo {
        final_url: fetched.final_url.into(),
        status_code: fetched.status_code,
        content_type: fetched.content_type,
        downloaded_bytes: fetched.downloaded_bytes,
    });
    Ok((html, report))
}
