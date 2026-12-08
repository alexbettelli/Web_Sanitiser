//! sanitiser-core
//!
//! Engine di sanitizzazione: non conosce terminale, argv o stdout.
//! Espone solo API pubbliche: input -> (output sanitizzato, report).

pub mod config;
pub mod report;
pub mod error;
pub mod input;
pub mod parser;
pub mod sanitizer;

pub use error::SanitiseError;
pub use report::SanitiseReport;

/// Sanitizza byte HTML UTF-8 e restituisce i byte risultanti e le azioni svolte.
/// La lettura e il salvataggio dei file sono responsabilità del chiamante.
pub fn sanitise(input: &[u8], policy: &config::Policy) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    sanitizer::engine::sanitise(input, policy)
}
