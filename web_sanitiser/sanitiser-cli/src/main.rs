mod cli;
mod output;

use anyhow::{bail, ensure, Context};
use clap::Parser;
use sanitiser_core::config::Policy;
use sanitiser_core::input::{self, AssetKind, Input};
use sanitiser_core::sanitise;

use cli::Args;

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let resolved = input::resolve_args(&args.inputs)?;
    let policy = Policy::default();

    for item in &resolved {
        match item {
            Input::File(p) => {
                let file = input::single_file(p)
                    .with_context(|| format!("impossibile preparare il file {}", p.display()))?;
                ensure!(
                    file.kind == AssetKind::Html,
                    "tipo di file non supportato: {} (richiesto .html, .htm o .xhtml)",
                    p.display()
                );

                let bytes = input::read_file(&file.absolute_path)
                    .with_context(|| format!("impossibile leggere il file {}", p.display()))?;
                let (output, report) = sanitise(&bytes, &policy)
                    .with_context(|| format!("impossibile elaborare il file {}", p.display()))?;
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
                println!("[url]       {}", u);
                bail!("URL riconosciuto ma download ed elaborazione non ancora supportati: {u}");
            }
        }
    }
    Ok(())
}
