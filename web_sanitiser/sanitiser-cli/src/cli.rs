// Con derive(Parser), clap usa i campi di Args e gli attributi command e arg
// per generare sia il codice che legge gli argomenti sia la guida --help.
use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "web-sanitizer",
    version,
    about = "Sanitiser per contenuti web",
    long_about = "Elabora pagine HTML in UTF-8 da file locali o URL HTTP/HTTPS.\n\
                  Salva nome.cleaned.html e nome.json accanto al file originale, \
                  senza sovrascrivere file esistenti.\n\
                  Nelle directory cerca ricorsivamente gli HTML, esclusi i file .cleaned.html.\n\
                  Per gli URL scrive url-host.cleaned.html e url-host.json nella cartella corrente, \
                  aggiungendo -2, -3 ecc. in caso di collisione. Se la policy rifiuta la pagina salva solo il JSON."
)]
pub(crate) struct Args {
    /// File TOML con regole HTML, script, URL e limiti di download.
    #[arg(long, value_name = "FILE")]
    pub(crate) config: Option<std::path::PathBuf>,

    /// File HTML (.html, .htm, .xhtml), directory, URL o liste di URL (uno per riga).
    /// È possibile combinarli nello stesso comando. Sono elaborati in sequenza.
    /// L'esecuzione si interrompe al primo errore.
    #[arg(required = true)]
    pub(crate) inputs: Vec<String>,
}
