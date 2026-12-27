mod cli;
mod output;

// anyhow fornisce le macro per uscire con un errore e Context per spiegarne la causa.
use anyhow::{bail, ensure, Context};
// Il trait Parser di clap rende disponibile Args::parse().
use clap::Parser;
// La libreria locale gestisce gli input e applica le regole definite dalla policy.
use sanitiser_core::config::Policy;
use sanitiser_core::input::{self, AssetKind, Input};
use sanitiser_core::sanitise;

use cli::Args;

fn main() -> anyhow::Result<()> {
    // Clap legge gli argomenti del terminale. resolve_args li classifica
    // come file, directory o URL ed espande le eventuali liste di URL.
    let args = Args::parse();
    let resolved = input::resolve_args(&args.inputs)?;

    // Leggiamo il TOML una sola volta, prima di elaborare file e directory.
    // La CLI apre il file e il core verifica il contenuto della configurazione.
    let policy = match args.config {
        Some(path) => {
            let text = std::fs::read_to_string(&path).with_context(|| {
                format!("impossibile leggere la configurazione {}", path.display())
            })?;
            Policy::from_toml(&text)
                .with_context(|| format!("configurazione TOML non valida: {}", path.display()))?
        }
        None => Policy::default(),
    };

    // Elaboriamo gli input in ordine. Il primo errore interrompe anche il ciclo;
    // un documento rifiutato invece viene contato e si passa al successivo.
    let mut rejected = 0;
    for item in &resolved {
        match item {
            Input::File(p) => {
                // p è il percorso. single_file verifica che punti a un file
                // e ne ricava il tipo dall'estensione, senza leggerne il contenuto.
                // In caso di errore, with_context aggiunge il percorso al messaggio
                // originale e l'operatore ? restituisce l'errore al chiamante di main.
                let file = input::single_file(p)
                    .with_context(|| format!("impossibile preparare il file {}", p.display()))?;

                // ensure! interrompe l'esecuzione se il tipo non è HTML.
                ensure!(
                    file.kind == AssetKind::Html,
                    "tipo di file non supportato: {} (richiesto .html, .htm o .xhtml)",
                    p.display()
                );

                rejected += usize::from(process_html(p, &policy)?);
            }
            Input::Directory(p) => {
                println!("[directory] {}", p.display());
                // Il core visita anche le sottocartelle. Ignoriamo gli altri asset
                // e gli HTML già generati per evitare file .cleaned.cleaned.html.
                for file in input::walk_directory(p)? {
                    let path = &file.absolute_path;
                    if file.kind == AssetKind::Html
                        && !path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .ends_with(".cleaned.html")
                    {
                        rejected += usize::from(process_html(path, &policy)?);
                    }
                }
            }
            Input::Url(u) => {
                // La CLI riconosce l'URL, ma il download non è ancora implementato.
                println!("[url]       {}", u);
                bail!("URL riconosciuto ma download ed elaborazione non ancora supportati: {u}");
            }
        }
    }
    // Exit code diverso da zero se almeno un documento è stato rifiutato.
    ensure!(
        rejected == 0,
        "documenti rifiutati dalla policy: {rejected}"
    );
    Ok(())
}

// File singoli e file trovati nelle directory seguono la stessa procedura.
// Restituisce true se la policy ha rifiutato il documento.
fn process_html(p: &std::path::Path, policy: &Policy) -> anyhow::Result<bool> {
    // Leggiamo l'intero file in memoria come sequenza di byte.
    let bytes = input::read_file(p)
        .with_context(|| format!("impossibile leggere il file {}", p.display()))?;

    // sanitise restituisce una coppia che separiamo in due variabili.
    // output contiene l'HTML sanitizzato, report elenca le modifiche.
    let (output, report) = sanitise(&bytes, policy)
        .with_context(|| format!("impossibile elaborare il file {}", p.display()))?;

    // Salviamo i due risultati accanto all'originale senza sovrascriverlo.
    // I percorsi restituiti servono per mostrare dove trovare i file.
    let (html_path, json_path) = output::save_results(p, &output, &report)?;

    let Some(html_path) = html_path else {
        println!("[rifiutato] {}: JSON: {}", p.display(), json_path.display());
        return Ok(true);
    };
    println!(
        "[elaborato] {}: azioni: {}; HTML: {}; JSON: {}",
        p.display(),
        report.actions.len(),
        html_path.display(),
        json_path.display()
    );
    Ok(false)
}
