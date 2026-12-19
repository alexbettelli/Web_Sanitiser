// Con derive(Parser), clap usa i campi di Args e gli attributi command e arg
// per generare sia il codice che legge gli argomenti sia la guida --help.
use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "web-sanitizer",
    version,
    about = "Sanitiser per contenuti web",
    long_about = "Elabora file HTML locali in UTF-8 usando la policy predefinita.\n\
                  Salva nome.cleaned.html e nome.json accanto al file originale, \
                  senza sovrascrivere file esistenti.\n\
                  Nelle directory cerca ricorsivamente gli HTML, esclusi i file .cleaned.html. Gli URL non sono ancora supportati."
)]
pub(crate) struct Args {
    /// File HTML locali (.html, .htm, .xhtml) e directory, elaborati in sequenza.
    /// L'esecuzione si interrompe al primo errore.
    #[arg(required = true)]
    pub(crate) inputs: Vec<String>,
}
