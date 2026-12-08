use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "web-sanitizer",
    version,
    about = "Sanitiser per contenuti web",
    long_about = "Elabora file HTML locali in UTF-8 usando la policy predefinita.\n\
                  Mostra il numero di azioni e la dimensione dell'HTML prodotto in memoria; \
                  non salva file né report JSON.\n\
                  Directory e URL vengono riconosciuti, ma non sono ancora elaborabili."
)]
pub(crate) struct Args {
    /// File HTML locali (.html, .htm, .xhtml), elaborati in sequenza.
    /// L'esecuzione si interrompe al primo errore.
    #[arg(required = true)]
    pub(crate) inputs: Vec<String>,
}
