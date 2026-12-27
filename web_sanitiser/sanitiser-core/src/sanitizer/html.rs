//! Regole di sanitizzazione della struttura HTML.
//!
//! Il chiamante passa il DOM costruito dal parser. Le funzioni pubbliche
//! lo modificano direttamente e restituiscono le azioni da aggiungere al report.
//! Le funzioni private riconoscono gli elementi, verificano le autorizzazioni
//! e costruiscono le posizioni delle modifiche nel documento.

use scraper::{ElementRef, Html, Node};

use crate::config::{parse_http_url, Policy, ScriptPolicy};
use crate::report::SanitiseAction;

/// Verifica il nome del tag e il namespace HTML, distinguendolo da SVG e MathML.
fn is_html_element(element: ElementRef<'_>, name: &str) -> bool {
    let tag = element.value();
    // L'identificatore del namespace non comporta alcuna richiesta HTTP.
    let namespace: &str = tag.name.ns.as_ref();
    namespace == "http://www.w3.org/1999/xhtml" && tag.name().eq_ignore_ascii_case(name)
}

/// Rimuove iframe, object ed embed HTML secondo la policy, senza scaricare risorse.
/// `remove_objects` vale sia per object sia per embed.
pub fn remove_embedded_elements(document: &mut Html, policy: &Policy) -> Vec<SanitiseAction> {
    let rule_for = |element: ElementRef<'_>| {
        let (rule, attribute) = if policy.html.remove_iframes && is_html_element(element, "iframe")
        {
            // srcdoc ha precedenza su src: il contenuto non proviene dall'URL indicato.
            if element.value().attr("srcdoc").is_some() {
                return Some("remove-iframe");
            }
            ("remove-iframe", "src")
        } else if policy.html.remove_objects && is_html_element(element, "object") {
            ("remove-object", "data")
        } else if policy.html.remove_objects && is_html_element(element, "embed") {
            ("remove-embed", "src")
        } else {
            return None;
        };

        // Solo un URL assoluto con origine attendibile fa eccezione alla rimozione.
        let trusted = element
            .value()
            .attr(attribute)
            .and_then(parse_http_url)
            .is_some_and(|url| {
                policy
                    .urls
                    .trusted_origins
                    .iter()
                    .any(|origin| origin.matches(&url))
            });
        (!trusted).then_some(rule)
    };

    // Salviamo le posizioni prima di modificare il DOM. Se un object contiene
    // un iframe e rimuoviamo entrambi, basta registrare il contenitore esterno.
    let candidates: Vec<_> = document
        .tree
        .root()
        .descendants()
        .filter_map(ElementRef::wrap)
        .filter_map(|element| {
            let rule = rule_for(element)?;
            if element
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|parent| rule_for(parent).is_some())
            {
                return None;
            }
            let action = SanitiseAction {
                rule: rule.to_string(),
                location: element_location(element),
                original_fragment: element.html(),
                replacement: String::new(),
            };
            Some((element.id(), action))
        })
        .collect();

    let mut actions = Vec::new();
    for (id, action) in candidates {
        if let Some(mut node) = document.tree.get_mut(id) {
            node.detach();
            actions.push(action);
        }
    }
    actions
}

/// Rimuove sempre l'attributo `srcdoc` dagli iframe rimasti nel documento.
/// Il suo contenuto è un intero documento HTML che le altre regole non ispezionano.
pub fn remove_srcdoc(document: &mut Html) -> Vec<SanitiseAction> {
    let iframes: Vec<_> = document
        .tree
        .root()
        .descendants()
        .filter_map(ElementRef::wrap)
        .filter(|element| is_html_element(*element, "iframe"))
        .filter_map(|element| {
            let value = element.value().attr("srcdoc")?;
            let escaped = value.replace('&', "&amp;").replace('"', "&quot;");
            let action = SanitiseAction {
                rule: "remove-srcdoc".to_string(),
                location: format!("{}/@srcdoc", element_location(element)),
                original_fragment: format!("srcdoc=\"{escaped}\""),
                replacement: String::new(),
            };
            Some((element.id(), action))
        })
        .collect();

    let mut actions = Vec::new();
    for (id, action) in iframes {
        let Some(mut node) = document.tree.get_mut(id) else {
            continue;
        };
        if let Node::Element(element) = node.value() {
            element.attrs.retain(|(name, _)| &*name.local != "srcdoc");
            actions.push(action);
        }
    }
    actions
}

/// Rimuove gli attributi il cui nome locale inizia con `on`, ignorando il caso.
///
/// Riceve il DOM tramite `&mut Html`: può modificarlo, mentre il chiamante
/// continua a possederlo. Conserva gli elementi, il testo e gli altri attributi.
/// Per esempio, da `<button onclick="evil()">Premi</button>` elimina solo onclick.
///
/// Prima raccoglie gli elementi interessati, poi ne modifica gli attributi.
/// Restituisce un'azione per ogni attributo rimosso: il chiamante potrà unire
/// queste azioni al report e passare il DOM alla regola successiva.
/// Il frammento è ricostruito dal DOM; la sostituzione vuota indica la rimozione.
pub fn remove_event_handlers(document: &mut Html) -> Vec<SanitiseAction> {
    // Fase 1: leggiamo il DOM senza modificarlo. Separare lettura e modifica
    // evita di mantenere prestiti immutabili dell'albero mentre lo mutiamo.
    let elements: Vec<_> = document
        .tree
        .root()
        // Visita la radice e tutti i suoi discendenti, compresi testo e commenti.
        .descendants()
        // wrap restituisce Some solo per i nodi elemento: gli altri sono scartati.
        .filter_map(ElementRef::wrap)
        .filter(|element| {
            // value dà accesso ai dati dell'elemento, tra cui la lista attrs.
            // any risponde: "Esiste almeno un attributo evento su questo tag?"
            // Qui usiamo solo il nome; il valore dell'attributo è ignorato con _.
            element
                .value()
                .attrs
                .iter()
                .any(|(name, _)| is_event_handler(name.local.as_ref()))
        })
        // Per ogni elemento selezionato conserviamo ID e posizione nel DOM.
        // Il vettore contiene queste coppie, non copie degli elementi HTML.
        .map(|element| (element.id(), element_location(element)))
        .collect();

    // Le azioni descrivono le modifiche effettuate; non sono ancora testo JSON.
    let mut actions = Vec::new();

    // Fase 2: la lettura iniziale è terminata e possiamo modificare il DOM.
    for (node_id, location) in elements {
        // Recupera il nodo modificabile tramite il suo ID. Se manca, passa oltre.
        let Some(mut node) = document.tree.get_mut(node_id) else {
            continue;
        };
        // Node è un enum: prendiamo i dati del caso Element, saltando altri tipi.
        let Node::Element(element) = node.value() else {
            continue;
        };

        // retain chiama questa closure per ogni attributo:
        // true = conserva l'attributo; false = rimuovi l'attributo.
        element.attrs.retain(|(name, value)| {
            // name.local è il nome senza prefisso, per esempio "onclick".
            if !is_event_handler(name.local.as_ref()) {
                // Questo return termina solo la closure per l'attributo corrente,
                // non l'intera remove_event_handlers. Gli attributi normali restano.
                return true;
            }

            // Siamo nel caso da rimuovere. Ricostruiamo il nome completo per il
            // report, includendo un eventuale prefisso come "xlink:".
            let attribute_name = match &name.prefix {
                Some(prefix) => format!("{prefix}:{}", name.local),
                None => name.local.to_string(),
            };
            // Il parser ha già interpretato le entità HTML. Per rappresentare
            // il valore tra virgolette nel report, riapplichiamo le escape.
            let escaped_value = value.replace('&', "&amp;").replace('"', "&quot;");

            // Registriamo cosa eliminiamo e dove, prima che retain lo rimuova.
            // @ distingue la posizione di un attributo da quella di un elemento.
            actions.push(SanitiseAction {
                rule: "remove-event-handler".to_string(),
                location: format!("{location}/@{attribute_name}"),
                original_fragment: format!("{attribute_name}=\"{escaped_value}\""),
                replacement: String::new(),
            });

            // Ultima espressione della closure: false ordina la rimozione.
            false
        });
    }

    // Ultima espressione della funzione: restituisce il vettore al chiamante.
    actions
}

/// Rimuove gli elementi script non autorizzati, insieme al loro contenuto.
///
/// Riceve il DOM modificabile e la policy in sola lettura. A differenza della
/// regola sugli eventi, può scollegare un intero elemento e i suoi discendenti.
///
/// is_script riconosce il tag; is_allowed_script decide se può rimanere.
/// Gli script HTML esterni sono verificati tramite src, quelli inline tramite
/// il contenuto esatto. Gli script in altri namespace, come SVG, sono rimossi.
/// Liste di autorizzazione vuote comportano la rimozione di tutti gli script.
///
/// Restituisce le azioni da aggiungere al report. Il DOM modificato potrà poi
/// essere serializzato dal chiamante. Non scarica né esegue JavaScript.
pub fn remove_disallowed_scripts(
    document: &mut Html,
    policy: &ScriptPolicy,
) -> Vec<SanitiseAction> {
    // Fase 1: individuiamo gli script da rimuovere e prepariamo i dati del report.
    // Acquisire le posizioni prima delle rimozioni mantiene gli indici originali:
    // il secondo script rimane script[2] anche se elimineremo il primo.
    let scripts: Vec<_> = document
        .tree
        .root()
        .descendants()
        // Considera solo i nodi elemento, come nella regola sugli eventi.
        .filter_map(ElementRef::wrap)
        // && richiede entrambe le condizioni: è uno script e NON è autorizzato.
        // filter seleziona i candidati, ma non li cancella dal documento.
        // *element passa la vista dell'elemento alle funzioni, senza copiare il DOM.
        .filter(|element| is_script(*element) && !is_allowed_script(*element, policy))
        .map(|element| {
            // element.html() conserva la rappresentazione HTML dello script
            // prima della rimozione. Non è necessariamente la grafia del file.
            let action = SanitiseAction {
                rule: "remove-disallowed-script".to_string(),
                location: element_location(element),
                original_fragment: element.html(),
                replacement: String::new(),
            };

            // Salviamo l'ID per ritrovare il nodo nel successivo ciclo modificabile.
            (element.id(), action)
        })
        .collect();

    let mut actions = Vec::new();

    // Fase 2: recuperiamo ogni candidato e lo scollegiamo dal documento.
    for (node_id, action) in scripts {
        if let Some(mut node) = document.tree.get_mut(node_id) {
            // detach scollega tutto il sottoalbero: non toglie solo gli attributi.
            // L'elemento e il suo contenuto non compariranno nell'HTML prodotto.
            node.detach();
            // Aggiungiamo l'azione dopo aver effettuato la rimozione.
            actions.push(action);
        }
    }

    // Il DOM è stato modificato direttamente; restituiamo solo le azioni.
    actions
}

/// Rimuove i meta refresh HTML, sia di ricaricamento sia di reindirizzamento.
///
/// Riceve il DOM modificabile e restituisce un'azione per ogni elemento rimosso.
/// La regola è restrittiva: elimina tutti i meta con http-equiv uguale a refresh,
/// senza interpretare il ritardo o l'eventuale URL contenuti in content.
/// Conserva gli altri meta, come charset e description, e il resto della pagina.
/// Il chiamante decide se applicarla; la funzione non effettua richieste di rete.
pub fn remove_meta_refresh(document: &mut Html) -> Vec<SanitiseAction> {
    // Fase 1: leggiamo il DOM e selezioniamo solo gli elementi meta refresh.
    // La posizione e il frammento vengono acquisiti prima delle rimozioni:
    // gli indici nel report si riferiscono quindi al documento ricevuto.
    let refreshes: Vec<_> = document
        .tree
        .root()
        .descendants()
        // Scartiamo i nodi di testo e i commenti: non cerchiamo stringhe HTML.
        .filter_map(ElementRef::wrap)
        .filter(|element| is_meta_refresh(*element))
        .map(|element| {
            let action = SanitiseAction {
                rule: "remove-meta-refresh".to_string(),
                location: element_location(element),
                original_fragment: element.html(),
                replacement: String::new(),
            };

            // L'ID serve per recuperare il nodo modificabile nel secondo ciclo.
            (element.id(), action)
        })
        .collect();

    let mut actions = Vec::new();

    // Fase 2: scollega ciascun meta selezionato e registra la rimozione.
    for (node_id, action) in refreshes {
        if let Some(mut node) = document.tree.get_mut(node_id) {
            // Eliminiamo l'intero elemento, non soltanto l'attributo http-equiv.
            // Il meta non comparirà nell'HTML prodotto da serialize_html.
            node.detach();
            actions.push(action);
        }
    }

    actions
}

/// Riconosce un meta refresh senza modificare il DOM.
/// È chiamata da remove_meta_refresh per decidere quali elementi scollegare.
/// Verifica il tag e il namespace HTML prima di leggere http-equiv, così un
/// attributo omonimo su un altro tipo di elemento non provoca la sua rimozione.
fn is_meta_refresh(element: ElementRef<'_>) -> bool {
    let tag = element.value();
    if !is_html_element(element, "meta") {
        return false;
    }

    // Se manca http-equiv, is_some_and restituisce false e il meta rimane.
    // Ignoriamo il caso e, come scelta restrittiva, anche gli spazi ASCII esterni.
    // Il parser ha già decodificato eventuali entità HTML nel valore.
    tag.attr("http-equiv")
        .is_some_and(|value| value.trim_ascii().eq_ignore_ascii_case("refresh"))
}

/// Riconosce un elemento con nome locale script, senza modificarlo.
/// È chiamata da remove_disallowed_scripts prima del controllo sulla policy.
/// Il namespace non viene verificato qui: se ne occupa is_allowed_script.
fn is_script(element: ElementRef<'_>) -> bool {
    // value accede ai dati del tag; name() ne legge il nome locale.
    // Il confronto ignora le differenze ASCII tra maiuscole e minuscole.
    element.value().name().eq_ignore_ascii_case("script")
}

/// Decide se un elemento già riconosciuto come script è autorizzato.
///
/// Riceve una vista dell'elemento e la policy; restituisce soltanto true o false.
/// Non rimuove nodi: remove_disallowed_scripts userà questa risposta per farlo.
/// Controlla prima la famiglia dell'elemento, poi src oppure il contenuto inline.
fn is_allowed_script(element: ElementRef<'_>, policy: &ScriptPolicy) -> bool {
    // Solo gli script HTML possono essere autorizzati. Gli script SVG vengono rimossi.
    if !is_html_element(element, "script") {
        return false;
    }

    // attr("src") restituisce Some(valore) se l'attributo esiste, None se manca.
    // Anche src="" entra nel ramo Some: un URL vuoto o invalido non deve
    // ripiegare sull'allow-list inline e ottenere un'autorizzazione diversa.
    match element.value().attr("src") {
        // Script esterno: config.rs verifica l'URL contro allowed_sources.
        Some(source) => policy.allows_source(source),
        // Script inline: text() visita i frammenti testuali; collect li unisce
        // in una String. config.rs la confronta esattamente con allowed_inline.
        None => policy.allows_inline(&element.text().collect::<String>()),
    }
}

/// Riconosce i nomi degli attributi che iniziano con on, ignorando il caso.
/// È usata da remove_event_handlers sia per selezionare gli elementi interessati
/// sia per decidere quali attributi eliminare. Non modifica il DOM.
/// Per esempio onclick e ONLOAD corrispondono, class e data-onclick no.
fn is_event_handler(name: &str) -> bool {
    // "on" occupa due byte ASCII. get(..2) prova a leggere quel prefisso senza
    // panic: se la stringa è troppo corta o il limite spezza UTF-8, dà None.
    name.get(..2)
        // Con Some verifica il prefisso; con None restituisce direttamente false.
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("on"))
}

/// Costruisce un percorso nel DOM con indici tra fratelli dello stesso tipo.
///
/// Riceve l'elemento interessato e restituisce una stringa per il campo location
/// del report, per esempio /html[1]/body[1]/button[2]. Non modifica il documento.
/// È usata dalle regole di rimozione. L'eventuale suffisso /@onclick
/// viene aggiunto da remove_event_handlers, non da questa funzione.
pub(crate) fn element_location(element: ElementRef<'_>) -> String {
    // Le parti vengono raccolte dal basso verso l'alto, partendo dall'elemento.
    let mut parts = Vec::new();

    // ancestors risale dal genitore verso la radice e non include l'elemento
    // iniziale. filter_map conserva solo gli antenati che sono elementi.
    // Così attraversiamo anche il nodo Fragment interno ai template.
    let ancestors = element.ancestors().filter_map(ElementRef::wrap);
    // once aggiunge l'elemento iniziale; chain prosegue con i suoi antenati.
    for element in std::iter::once(element).chain(ancestors) {
        // L'indice conta solo i fratelli precedenti con lo stesso nome
        // qualificato. Tra due button, un p o un commento non conta.
        let index = element
            .prev_siblings()
            .filter_map(ElementRef::wrap)
            .filter(|sibling| sibling.value().name == element.value().name)
            .count()
            // Gli indici partono da 1: nessun fratello uguale prima => indice 1.
            + 1;

        // Esempio della raccolta: button[2], poi body[1], poi html[1].
        parts.push(format!("{}[{index}]", element.value().name()));
    }

    // Invertiamo le parti per passare dall'ordine elemento->radice a radice->elemento.
    parts.reverse();
    // Uniamo con / e aggiungiamo lo / iniziale, ottenendo il percorso completo.
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests;
