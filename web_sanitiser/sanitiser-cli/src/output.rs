//! Salvataggio dell'HTML e del report accanto al file di input.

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

pub(crate) fn save_results(
    input: &Path,
    html: &[u8],
    report: &SanitiseReport,
) -> anyhow::Result<(Option<PathBuf>, PathBuf)> {
    let html_path = input.with_extension("cleaned.html");
    let json_path = input.with_extension("json");
    let rejected = is_rejected(report);
    let json = serde_json::to_vec_pretty(&serde_json::json!({
        "input": input.to_string_lossy(),
        "status": if rejected {
            "rejected"
        } else if report.actions.is_empty() {
            "clean"
        } else {
            "sanitized"
        },
        "actions": &report.actions,
    }))?;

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
