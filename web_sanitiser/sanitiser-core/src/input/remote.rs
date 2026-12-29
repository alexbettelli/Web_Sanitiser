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
            // 301 e 308 sono permanenti, 302 e 307 temporanei. Il 303 rimanda
            // a un'altra risorsa da leggere con GET. Qui partiamo sempre da GET.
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
            // Location può essere relativo (es. "/pagina"). Al prossimo giro
            // request verifica da capo schema, host e IP anche se cambia dominio.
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
    // Un dominio può risolvere su più IP. Il client potrebbe usarne uno
    // qualsiasi, quindi basta un solo indirizzo vietato per bloccare l'host.
    if addresses.is_empty() || addresses.iter().any(|&addr| !allowed(addr)) {
        return Err(blocked());
    }

    // Riutilizziamo gli IP verificati senza una seconda risoluzione DNS.
    // L'URL conserva il nome originale per Host e per la verifica TLS.
    let client = Client::builder()
        // Un proxy di sistema potrebbe risolvere il nome per conto nostro.
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
        .connect_timeout(Duration::from_secs(policy.connect_timeout_secs.get()))
        // Il ciclo in fetch_with deve poter contare e validare ogni richiesta.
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
    // Conserviamo anche i parametri originali per il report o l'errore.
    let content_type = content_type.to_owned();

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

    // Una firma può essere divisa tra due blocchi HTTP. Esaminiamo una sola
    // volta l'inizio del corpo già raccolto, prima di passarlo al parser HTML.
    if let Some(detected) = sniff_binary(&body) {
        return Err(InputError::ContentTypeMismatch {
            content_type,
            detected,
        });
    }

    Ok(FetchResult {
        downloaded_bytes: body.len(),
        body,
        final_url,
        status_code,
        content_type: Some(content_type),
    })
}

/// Cerca indizi di un formato incompatibile con HTML o XHTML.
/// L'assenza di una firma non garantisce che il documento sia HTML valido.
fn sniff_binary(body: &[u8]) -> Option<&'static str> {
    // Firme iniziali espresse come caratteri ASCII o byte esadecimali (\xNN).
    // Alcuni formati, come PDF e GIF, iniziano con soli caratteri stampabili.
    const SIGNATURES: &[(&[u8], &str)] = &[
        (b"%PDF-", "application/pdf"), // 25 50 44 46 2D precede la versione PDF
        (b"\x89PNG\r\n\x1A\n", "image/png"), // 89 50 4E 47 0D 0A 1A 0A identifica PNG
        (b"\xFF\xD8\xFF", "image/jpeg"), // FF D8 apre JPEG, FF introduce il marcatore successivo
        (b"GIF87a", "image/gif"),      // GIF nella versione 87a
        (b"GIF89a", "image/gif"),      // GIF nella versione 89a
        (b"PK\x03\x04", "application/zip"), // PK 03 04 apre una voce ZIP
        (b"PK\x05\x06", "application/zip"), // PK 05 06 a inizio file indica uno ZIP vuoto
        (b"PK\x07\x08", "application/zip"), // PK 07 08 può aprire uno ZIP multivolume
        (b"MZ", "application/x-msdownload"), // 4D 5A apre l'intestazione DOS degli eseguibili Windows
    ];

    // Usiamo la dimensione del campione e i byte di controllo definiti in
    // https://mimesniff.spec.whatwg.org/ senza implementare la classificazione completa.
    let sample = &body[..body.len().min(1445)];
    // Ignoriamo il BOM UTF-8 (EF BB BF) e gli spazi iniziali. Una firma
    // citata nel testo di un paragrafo non è una firma di inizio file.
    let prefix = sample
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(sample)
        .trim_ascii_start();
    for &(signature, format) in SIGNATURES {
        if prefix.starts_with(signature) {
            return Some(format);
        }
    }

    // Per i formati sconosciuti cerchiamo byte di controllo come NUL (00).
    // Tab (09), LF (0A), salto pagina (0C) e CR (0D) sono spazi HTML ammessi.
    if sample
        .iter()
        .any(|&byte| matches!(byte, 0x00..=0x08 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F))
    {
        return Some("application/octet-stream");
    }
    None
}

#[cfg(test)]
mod tests;
