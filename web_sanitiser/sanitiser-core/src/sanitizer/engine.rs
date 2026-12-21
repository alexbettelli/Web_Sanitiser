//! Coordinamento della pipeline HTML, indipendente da file e CLI.

use crate::config::Policy;
use crate::parser::html::{parse_html, serialize_html};
use crate::report::SanitiseReport;
use crate::sanitizer::html::{
    remove_disallowed_scripts, remove_embedded_elements, remove_event_handlers, remove_meta_refresh,
};
use crate::SanitiseError;

pub(crate) fn sanitise(
    input: &[u8],
    policy: &Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    let mut document = parse_html(input)?;
    let mut report = SanitiseReport::default();

    // Rimuoviamo prima i sottoalberi interi per conservare il frammento
    // originale nel report ed evitare azioni superflue sui loro discendenti.
    if policy.html.remove_iframes || policy.html.remove_objects {
        report
            .actions
            .extend(remove_embedded_elements(&mut document, &policy.html));
    }
    if policy.html.remove_event_handlers {
        report.actions.extend(remove_event_handlers(&mut document));
    }
    report
        .actions
        .extend(remove_disallowed_scripts(&mut document, &policy.scripts));
    if policy.html.remove_meta_refresh {
        report.actions.extend(remove_meta_refresh(&mut document));
    }

    Ok((serialize_html(&document), report))
}
