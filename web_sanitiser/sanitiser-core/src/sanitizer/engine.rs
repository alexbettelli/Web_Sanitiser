//! Coordinamento della pipeline HTML, indipendente da file e CLI.

use crate::config::Policy;
use crate::parser::html::{parse_html, serialize_html};
use crate::report::SanitiseReport;
use crate::sanitizer::html::{
    remove_disallowed_scripts, remove_event_handlers, remove_meta_refresh,
};
use crate::SanitiseError;

pub(crate) fn sanitise(
    input: &[u8],
    policy: &Policy,
) -> Result<(Vec<u8>, SanitiseReport), SanitiseError> {
    let mut document = parse_html(input)?;
    let mut report = SanitiseReport::default();

    report.actions.extend(remove_event_handlers(&mut document));
    report.actions.extend(remove_disallowed_scripts(&mut document, &policy.scripts));
    report.actions.extend(remove_meta_refresh(&mut document));

    Ok((serialize_html(&document), report))
}
