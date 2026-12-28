//! Lettura asincrona di documenti remoti, senza parsing o sanitizzazione.

use std::net::SocketAddr;
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, LOCATION};
use reqwest::{redirect, Client, Response};
use url::Url;

use super::source::is_supported_scheme;
use crate::error::{InputError, InputResult};
use crate::policy::{remote::is_public_ip, RemotePolicy};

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

/// Scarica un documento HTML da una destinazione pubblica HTTP o HTTPS.
pub async fn fetch_url(url: &Url, policy: &RemotePolicy) -> InputResult<FetchResult> {
    fetch_with(url, policy, |addr| is_public_ip(addr.ip())).await
}

// Nei test si autorizza soltanto l'indirizzo del server locale di prova.
async fn fetch_with(
    url: &Url,
    policy: &RemotePolicy,
    allowed: impl Fn(SocketAddr) -> bool,
) -> InputResult<FetchResult> {
    let download = async {
        let mut current = url.clone();
        let mut redirects = 0;
        loop {
            let response = request(&current, policy, &allowed).await?;
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return read_response(response, policy).await;
            }

            redirects += 1;
            if redirects > policy.max_redirects {
                return Err(InputError::TooManyRedirects {
                    url: url.to_string(),
                    count: redirects,
                    limit: policy.max_redirects,
                });
            }
            // Ogni redirect seguito aggiunge una richiesta a quella iniziale.
            if redirects >= policy.max_requests.get() {
                return Err(InputError::TooManyRequests {
                    url: url.to_string(),
                    limit: policy.max_requests.get(),
                });
            }
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| InputError::InvalidRedirect {
                    url: current.to_string(),
                })?;
            current = current.join(location)?;
        }
    };

    // Il tempo a disposizione non riparte da zero dopo un redirect.
    tokio::time::timeout(Duration::from_secs(policy.timeout_secs.get()), download)
        .await
        .map_err(|_| InputError::Timeout {
            url: url.to_string(),
        })?
}

/// Valida la destinazione prima di ogni singola richiesta, inclusi i redirect.
async fn request(
    url: &Url,
    policy: &RemotePolicy,
    allowed: &impl Fn(SocketAddr) -> bool,
) -> InputResult<Response> {
    if !is_supported_scheme(url) {
        return Err(InputError::SchemeNotAllowed {
            scheme: url.scheme().to_string(),
            allowed: vec!["http".into(), "https".into()],
        });
    }

    // Per gli URL HTTP e HTTPS host e porta (eventualmente implicita) sono noti.
    let host = url.host_str().ok_or(url::ParseError::EmptyHost)?;
    let port = url
        .port_or_known_default()
        .ok_or(url::ParseError::InvalidPort)?;
    let blocked = || InputError::BlockedDestination {
        host: host.to_owned(),
    };
    let name = host.trim_end_matches('.');
    if !url.username().is_empty()
        || url.password().is_some()
        || name == "localhost"
        || name.ends_with(".localhost")
    {
        return Err(blocked());
    }

    // lookup_host vuole gli indirizzi IPv6 senza le parentesi dell'URL.
    let addresses: Vec<_> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
        .await
        .map_err(|source| InputError::Dns {
            host: host.to_owned(),
            source,
        })?
        .collect();
    if addresses.is_empty() || addresses.iter().any(|&addr| !allowed(addr)) {
        return Err(blocked());
    }

    // Riutilizziamo gli IP verificati senza una seconda risoluzione DNS.
    // L'URL conserva il nome originale per Host e per la verifica TLS.
    let client = Client::builder()
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
        .connect_timeout(Duration::from_secs(policy.connect_timeout_secs.get()))
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|source| http_error(url, source))?;
    client
        .get(url.clone())
        .send()
        .await
        .map_err(|source| http_error(url, source))
}

fn http_error(url: &Url, source: reqwest::Error) -> InputError {
    let url = url.to_string();
    if source.is_timeout() {
        InputError::Timeout { url }
    } else {
        InputError::Http { url, source }
    }
}

async fn read_response(mut response: Response, policy: &RemotePolicy) -> InputResult<FetchResult> {
    let final_url = response.url().clone();
    let status_code = response.status().as_u16();
    if !response.status().is_success() {
        return Err(InputError::HttpStatus {
            url: final_url.to_string(),
            status_code,
        });
    }

    // Accettiamo un solo Content-Type HTML, anche con parametri come charset.
    let mut types = response.headers().get_all(CONTENT_TYPE).iter();
    let content_type = match (types.next(), types.next()) {
        (Some(value), None) => value.to_str().unwrap_or("non valido"),
        (None, _) => "assente",
        _ => "duplicato",
    };
    let mime = content_type.split(';').next().unwrap_or("").trim();
    if !mime.eq_ignore_ascii_case("text/html")
        && !mime.eq_ignore_ascii_case("application/xhtml+xml")
    {
        return Err(InputError::UnsupportedContentType {
            content_type: content_type.to_owned(),
        });
    }
    let content_type = Some(content_type.to_owned());

    // Content-Length può mancare. Contiamo i byte prima di accodarli al corpo.
    let limit = policy.max_response_bytes.get();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|source| http_error(&final_url, source))?
    {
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
