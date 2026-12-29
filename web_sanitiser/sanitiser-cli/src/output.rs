//! Salvataggio dell'HTML e del report per file locali e pagine remote.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use sanitiser_core::SanitiseReport;

/// Il core segnala il rifiuto con azioni `reject-url-*`.
pub(crate) fn is_rejected(report: &SanitiseReport) -> bool {
    report
        .actions
        .iter()
        .any(|action| action.rule.starts_with("reject-"))
}

/// Usa solo l'host originale, senza percorsi o parametri dell'URL.
/// L'estensione .html permette di riusare i nomi previsti per i file locali.
pub(crate) fn remote_path(dir: &Path, host: &str) -> io::Result<PathBuf> {
    // Lasciamo spazio per suffisso ed estensioni. Sostituiamo anche i due
    // punti degli IPv6, che Windows non ammette nei nomi dei file.
    let name: String = host
        .chars()
        .take(100)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut path = dir.join(format!("url-{name}.html"));
    let mut index = 2;
    // Due URL dello stesso host possono indicare pagine diverse. Se anche
    // un solo nome è occupato, usiamo lo stesso nuovo suffisso per la coppia.
    while path.try_exists()?
        || path.with_extension("cleaned.html").try_exists()?
        || path.with_extension("json").try_exists()?
    {
        path = dir.join(format!("url-{name}-{index}.html"));
        index += 1;
    }
    Ok(path)
}

pub(crate) fn save_results(
    input: &str,
    path: &Path,
    html: &[u8],
    report: &SanitiseReport,
) -> anyhow::Result<(Option<PathBuf>, PathBuf)> {
    let html_path = path.with_extension("cleaned.html");
    let json_path = path.with_extension("json");
    let rejected = is_rejected(report);
    let mut json = serde_json::to_value(report)?;
    // status descrive le azioni del motore. Una risposta HTTP 200 può
    // produrre tutti e tre gli esiti, compreso il rifiuto della pagina.
    json["input"] = input.into();
    json["status"] = if rejected {
        "rejected"
    } else if report.actions.is_empty() {
        "clean"
    } else {
        "sanitized"
    }
    .into();
    let json = serde_json::to_vec_pretty(&json)?;

    // Un documento rifiutato produce solo il report, mai un file HTML.
    if rejected {
        File::create_new(&json_path)
            .and_then(|mut file| file.write_all(&json))
            .with_context(|| {
                format!("impossibile creare il report JSON {}", json_path.display())
            })?;
        return Ok((None, json_path));
    }

    // create_new rifiuta file già esistenti. Apriamo entrambi gli output
    // prima di scrivere, così una collisione non lascia un HTML completo da solo.
    let mut html_file = File::create_new(&html_path)
        .with_context(|| format!("impossibile creare l'output HTML {}", html_path.display()))?;
    let mut json_file = match File::create_new(&json_path) {
        Ok(file) => file,
        Err(error) => {
            drop(html_file);
            let _ = fs::remove_file(&html_path);
            return Err(error).with_context(|| {
                format!("impossibile creare il report JSON {}", json_path.display())
            });
        }
    };

    let written = (|| -> io::Result<()> {
        html_file.write_all(html)?;
        json_file.write_all(&json)
    })();
    // Chiudiamo gli handle anche su Windows prima dell'eventuale rimozione.
    drop(html_file);
    drop(json_file);
    if let Err(error) = written {
        // Rimuoviamo solo gli output creati da questa chiamata.
        let _ = fs::remove_file(&html_path);
        let _ = fs::remove_file(&json_path);
        return Err(error).with_context(|| {
            format!(
                "impossibile scrivere gli output {} e {}",
                html_path.display(),
                json_path.display()
            )
        });
    }

    Ok((Some(html_path), json_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sanitiser_core::{policy::Policy, report::DownloadInfo, sanitise};

    #[test]
    fn remote_outputs_preserve_existing_files_and_report_downloads() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("web-sanitiser-output-{}", std::process::id()));
        fs::create_dir(&dir)?;
        fs::write(dir.join("url-site.test.json"), "precedente")?;
        fs::write(dir.join("url-site.test-2.cleaned.html"), "precedente")?;

        let input = "https://site.test/start";
        let report = SanitiseReport {
            actions: Vec::new(),
            remote: Some(DownloadInfo {
                final_url: "https://site.test/end".into(),
                status_code: 200,
                content_type: Some("text/html".into()),
                downloaded_bytes: 9,
            }),
        };
        let path = remote_path(&dir, "site.test")?;
        let (html, json) = save_results(input, &path, b"<p>OK</p>", &report)?;
        assert_eq!(json, dir.join("url-site.test-3.json"));
        assert_eq!(fs::read(html.unwrap())?, b"<p>OK</p>");
        let data: serde_json::Value = serde_json::from_slice(&fs::read(json)?)?;
        assert_eq!(data["input"], input);
        assert_eq!(data["status"], "clean");
        assert_eq!(data["remote"]["final_url"], "https://site.test/end");
        assert_eq!(data["remote"]["downloaded_bytes"], 9);
        assert_eq!(
            fs::read_to_string(dir.join("url-site.test.json"))?,
            "precedente"
        );
        assert_eq!(
            fs::read_to_string(dir.join("url-site.test-2.cleaned.html"))?,
            "precedente"
        );

        let policy = Policy::from_toml("[urls]\nscheme_action = 'reject'")?;
        let (body, mut rejected) = sanitise(b"<a href='javascript:void(0)'>Test</a>", &policy)?;
        rejected.remote = report.remote;
        let path = remote_path(&dir, "site.test")?;
        let (html, json) = save_results(input, &path, &body, &rejected)?;
        assert!(html.is_none());
        assert!(!dir.join("url-site.test-4.cleaned.html").exists());
        let data: serde_json::Value = serde_json::from_slice(&fs::read(json)?)?;
        assert_eq!(data["status"], "rejected");
        assert_eq!(data["remote"]["status_code"], 200);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
