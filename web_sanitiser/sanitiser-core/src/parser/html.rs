//! Parsing e serializzazione di documenti HTML tramite `scraper`.

use std::str::Utf8Error;

use scraper::Html;

/// Costruisce il DOM di un documento HTML codificato in UTF-8.
///byte HTML -> DOM
/// I byte non validi in UTF-8 producono un errore. L'HTML malformato viene
/// invece recuperato dal parser secondo le regole HTML5.
/// Questa funzione costruisce il documento senza applicare sanitizzazione.
pub fn parse_html(input: &[u8]) -> Result<Html, Utf8Error> {
    let html = std::str::from_utf8(input)?;

    Ok(Html::parse_document(html))
}

/// Converte il DOM in byte HTML codificati in UTF-8.
///DOM -> byte HTML
/// La serializzazione segue la struttura attuale del DOM: non conserva
/// necessariamente la formattazione originale e non applica sanitizzazione.
pub fn serialize_html(document: &Html) -> Vec<u8> {
    document.html().into_bytes()
}

#[cfg(test)]
mod tests;
