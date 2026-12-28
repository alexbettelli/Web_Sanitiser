//! Lettura asincrona di documenti remoti, senza parsing o sanitizzazione.

use std::time::Duration;

use reqwest::{header::CONTENT_TYPE, redirect, Client};
use url::Url;

use super::source::is_supported_scheme;
use crate::error::{InputError, InputResult};
use crate::policy::RemotePolicy;

/// Corpo e metadati della risposta finale, dopo eventuali redirect.
#[derive(Debug)]
pub struct FetchResult {
    pub body: Vec<u8>,
    pub final_url: Url,
    pub status_code: u16,
    /// Valore dell'header, inclusi eventuali parametri come il charset.
    pub content_type: Option<String>,
    pub downloaded_bytes: usize,
}

/// Scarica una risorsa HTTP o HTTPS all'interno di un runtime Tokio.
///
/// Usare solo con destinazioni e redirect controllati. Il client non verifica
/// ancora gli indirizzi IP delle destinazioni né impone un tipo di contenuto.
pub async fn fetch_url(url: &Url, policy: &RemotePolicy) -> InputResult<FetchResult> {
    if !is_supported_scheme(url) {
        return Err(InputError::SchemeNotAllowed {
            scheme: url.scheme().to_string(),
            allowed: vec!["http".into(), "https".into()],
        });
    }

    let http_error = |source: reqwest::Error| {
        let url = source.url().unwrap_or(url).to_string();
        if source.is_timeout() {
            InputError::Timeout { url }
        } else {
            InputError::Http { url, source }
        }
    };

    // La richiesta iniziale occupa già un posto nel limite delle richieste.
    let redirects = policy.max_redirects.min(policy.max_requests.get() - 1);
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(policy.connect_timeout_secs.get()))
        .timeout(Duration::from_secs(policy.timeout_secs.get()))
        .redirect(redirect::Policy::limited(redirects))
        .retry(reqwest::retry::never())
        .build()
        .map_err(http_error)?;
    let mut response = client.get(url.clone()).send().await.map_err(http_error)?;

    let final_url = response.url().clone();
    let status_code = response.status().as_u16();
    if !response.status().is_success() {
        return Err(InputError::HttpStatus {
            url: final_url.to_string(),
            status_code,
        });
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    // Content-Length può mancare. Contiamo i byte prima di accodarli al corpo.
    let limit = policy.max_response_bytes.get();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(http_error)? {
        let actual = body.len() as u64 + chunk.len() as u64;
        if actual > limit {
            return Err(InputError::ResponseTooLarge {
                url: final_url.to_string(),
                actual,
                limit,
            });
        }
        body.extend_from_slice(&chunk);
    }

    Ok(FetchResult {
        downloaded_bytes: body.len(),
        body,
        final_url,
        status_code,
        content_type,
    })
}

#[cfg(test)]
mod tests;
