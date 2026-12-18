//! Salvataggio dell'HTML e del report accanto al file di input.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use sanitiser_core::SanitiseReport;

pub(crate) fn save_results(
    input: &Path,
    html: &[u8],
    report: &SanitiseReport,
) -> anyhow::Result<(PathBuf, PathBuf)> {
    let html_path = input.with_extension("cleaned.html");
    let json_path = input.with_extension("json");
    let json = serde_json::to_vec_pretty(&serde_json::json!({
        "input": input.to_string_lossy(),
        "status": if report.actions.is_empty() { "clean" } else { "sanitized" },
        "actions": &report.actions,
    }))?;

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

    Ok((html_path, json_path))
}
