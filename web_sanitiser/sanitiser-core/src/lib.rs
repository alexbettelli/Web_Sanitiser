//! sanitiser-core
//!
//! Engine di sanitizzazione: non conosce terminale, argv o stdout.
//! Espone solo API pubbliche: input -> (output sanitizzato, report).

pub mod policy;
// Mantiene validi gli import esistenti di sanitiser_core::config.
pub use policy as config;
pub mod error;
pub mod input;
pub mod parser;
pub mod report;
pub mod sanitizer;

pub use error::SanitiseError;
pub use report::SanitiseReport;

/// Sanitizza byte HTML UTF-8 e restituisce i byte risultanti e le azioni svolte.
/// La lettura e il salvataggio dei file sono responsabilità del chiamante.
pub fn sanitise(
    input: &[u8],
    policy: &policy::Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    sanitizer::engine::sanitise(input, policy)
}
