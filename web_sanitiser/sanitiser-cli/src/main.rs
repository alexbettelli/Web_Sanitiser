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

    // Tutti i file di questa esecuzione usano le stesse regole predefinite.
    let policy = Policy::default();

    // Elaboriamo gli input in ordine. Il primo errore interrompe anche il ciclo.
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

                // Leggiamo l'intero file in memoria come sequenza di byte.
                let bytes = input::read_file(&file.absolute_path)
                    .with_context(|| format!("impossibile leggere il file {}", p.display()))?;

                // sanitise restituisce una coppia che separiamo in due variabili.
                // output contiene l'HTML sanitizzato, report elenca le modifiche.
                let (output, report) = sanitise(&bytes, &policy)
                    .with_context(|| format!("impossibile elaborare il file {}", p.display()))?;

                // Salviamo i due risultati accanto all'originale senza sovrascriverlo.
                // I percorsi restituiti servono per mostrare dove trovare i file.
                let (html_path, json_path) = output::save_results(p, &output, &report)?;

                println!(
                    "[elaborato] {}: azioni: {}; HTML: {}; JSON: {}",
                    p.display(),
                    report.actions.len(),
                    html_path.display(),
                    json_path.display()
                );
            }
            Input::Directory(p) => {
                // Per ora elenchiamo soltanto i file. Dopo l'elenco, bail!
                // restituisce un errore per segnalare che nessun file è stato elaborato.
                println!("[directory] {}", p.display());
                for f in input::walk_directory(p)? {
                    println!(
                        "            -> {} ({:?})",
                        f.relative_path.display(),
                        f.kind
                    );
                }
                bail!(
                    "directory riconosciuta ma elaborazione non ancora supportata: {}",
                    p.display()
                );
            }
            Input::Url(u) => {
                // La CLI riconosce l'URL, ma il download non è ancora implementato.
                println!("[url]       {}", u);
                bail!("URL riconosciuto ma download ed elaborazione non ancora supportati: {u}");
            }
        }
    }
    Ok(())
}
