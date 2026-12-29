# Web Sanitiser — Guida interna

Il programma controlla pagine HTML in UTF-8. Puoi consegnargli un file, un albero di directory, un URL HTTP/HTTPS, una lista di URL o una combinazione di questi input. Per ogni pagina accettata, la CLI salva una copia HTML e un report JSON. Per una pagina rifiutata dalla policy salva solo il report.

[Stato](#stato-del-progetto) · [Prova locale](#prova-locale) · [Prova remota](#prova-remota) · [Architettura](#percorso-dei-dati) · [Policy](#configurazione) · [Verifiche](#test-e-verifiche) · [Prossimi passi](#lavoro-rimanente)

## Stato del progetto

| Fase | Cosa puoi verificare oggi | Dove iniziare a leggere |
|---|---|---|
| 1 · HTML locale | File e directory, parsing, regole HTML, copia e report | [Motore](src/sanitizer/engine.rs) |
| 2 · Configurazione | Una policy TOML per tutti gli input del comando | [Policy](src/policy/mod.rs) |
| 3 · Ispezione URL | Il motore controlla gli indirizzi presenti nella pagina e può rimuoverli, riscriverli, mostrare avvisi o rifiutare il documento | [Regole URL](src/sanitizer/urls.rs) |
| 4 · Download remoto | La CLI scarica la pagina principale, applica lo stesso motore e registra i dati HTTP | [Client](src/input/remote.rs) e [CLI](../sanitiser-cli/src/main.rs) |
| 5–9 | Restano le risorse incorporate, la concorrenza, il completamento della CLI, il corpus di prova e i benchmark | [Roadmap](../../README.md) |

**Fase 4 · Controllo del formato.** Il client verifica il `Content-Type` e cerca nei primi byte della risposta indizi di un formato incompatibile con HTML. Questo controllo (*content sniffing*, pagina 2 della [consegna](../../final_project.pdf)) precede il parsing. Consulta [firme, esempi e limiti](#come-riconosciamo-un-file-binario) per capire quali casi vengono bloccati.

### Quale percorso mi serve?

- Se hai già l’HTML, parti dalla prova locale. Un link presente nel file viene esaminato senza aprire il sito collegato.
- Se hai solo un indirizzo, parti dalla prova remota. Il client scarica il documento principale e segue gli eventuali redirect HTTP entro i limiti impostati.
- Se vuoi scaricare anche immagini, fogli di stile o script che la pagina cita, quel lavoro rientra nella fase 5. Oggi la copia può ancora contenere riferimenti esterni.

## Prova locale

Apri il terminale in [`web_sanitiser/`](../), dove si trovano `Cargo.toml` e `policy.example.toml`. Per le prove è stata usata la toolchain Rust 1.94.0. I comandi seguenti partono sempre da questa directory.

Crea `pagina.html` in UTF-8 con questa riga.

```html
<p onclick="saluta()">Ciao</p><a href="javascript:void(0)">Apri</a>
```

```powershell
cargo run -- pagina.html
```

**Primo file · `pagina.cleaned.html`**

```html
<html><head></head><body><p>Ciao</p><a>Apri</a></body></html>
```

Il paragrafo conserva la parola Ciao, ma il clic non chiama più `saluta()`. Il lettore vede ancora Apri. L’elemento `a` ha perso `href` e quindi la sua destinazione. Il parser ha aggiunto i contenitori della pagina. L’originale è rimasto al suo posto.

**Secondo file · `pagina.json`**

```json
{
  "actions": [
    {
      "location": "/html[1]/body[1]/p[1]/@onclick",
      "original_fragment": "onclick=\"saluta()\"",
      "replacement": "",
      "rule": "remove-event-handler"
    },
    {
      "location": "/html[1]/body[1]/a[1]/@href",
      "original_fragment": "href=\"javascript:void(0)\"",
      "replacement": "",
      "rule": "remove-url-scheme"
    }
  ],
  "input": "pagina.html",
  "status": "sanitized"
}
```

Le due azioni corrispondono alle due modifiche. `location` indica il punto nell’albero HTML (DOM), `rule` la regola e `original_fragment` il frammento di partenza. Qui `replacement` è vuoto. Quando il motore elimina un URL da un elenco, questo campo può invece contenere le alternative conservate. Il report può includere testo rimosso e indirizzi sensibili.

**Per ripetere la prova** sposta entrambi i risultati o cambia il nome del file di partenza. Se uno dei nomi è occupato, la CLI si ferma. Anche `pagina.htm` e `pagina.html` nella stessa cartella produrrebbero gli stessi nomi.

## Prova remota

```powershell
cargo run -- https://example.com
```

L’input è ora un indirizzo. Il programma acquisisce i byte, li passa al motore e scrive i risultati nella **directory di esecuzione**.

- `url-example.com.cleaned.html` contiene la pagina restituita dal motore. Aprila come testo per confrontare gli elementi con le azioni registrate.
- `url-example.com.json` contiene i campi del caso locale e aggiunge `remote`. L’estratto seguente mostra i valori osservati durante una prova. Il server può cambiare la pagina nel tempo.

```json
{
  "input": "https://example.com/",
  "remote": {
    "content_type": "text/html; charset=utf-8",
    "downloaded_bytes": 577,
    "final_url": "https://example.com/",
    "status_code": 200
  },
  "status": "sanitized"
}
```

`input` è l’URL iniziale normalizzato. `final_url` può cambiare dopo i redirect. `downloaded_bytes` misura il corpo ricevuto prima delle modifiche. Il codice HTTP 200 descrive l’esito di rete. Per sapere se la pagina è stata modificata o rifiutata, guarda `status` e `actions`.

La CLI usa solo l’host iniziale per i nomi. Due percorsi sullo stesso host possono quindi avere lo stesso nome di partenza. Se il nome è occupato sceglie `url-example.com-2.cleaned.html` e `url-example.com-2.json`, poi `-3` e così via. Percorso e query dell’URL restano nel report.

### Directory, liste e input misti

| Comando da eseguire | Cosa accade |
|---|---|
| `cargo run -- sito` | Visita anche le sottocartelle. Le copie e i report restano accanto a ciascun originale. |
| `cargo run -- uno.htm due.xhtml` | Elabora i file nell’ordine indicato. Ciascuno ha il proprio report. |
| `cargo run -- urls.txt` | Espande la lista mantenendo ordine e duplicati. Ogni voce richiede un download. |
| `cargo run -- pagina.html urls.txt https://example.com` | Elabora il file, poi le voci della lista e infine l’URL diretto. Usa un originale locale senza output preesistenti. |
| `cargo run -- --config policy.example.toml https://example.com` | Legge la configurazione una sola volta e la passa al core. |

Esempio di `urls.txt` in UTF-8.

```text
# Pagine da controllare
https://example.com/

https://example.org/
```

Le righe vuote e quelle che iniziano con `#` dopo la rimozione degli spazi sono ignorate. Serve almeno una voce valida. Una riga utile non valida fa trattare l’intero documento come file ordinario. Un normale `.txt` fallisce quindi il controllo sull’estensione HTML.

La scansione delle directory seleziona `.html`, `.htm` e `.xhtml`, salta i nomi nascosti con punto iniziale e le copie `.cleaned.html` e non segue i collegamenti simbolici incontrati. Non espande automaticamente i `.txt` trovati durante la scansione. Un file di tipo diverso indicato esplicitamente produce errore.

### Come interpretare lo stato e il codice di uscita

| Evento | Risultato per la pagina | Cosa succede dopo |
|---|---|---|
| `clean` | HTML e JSON con `actions` vuoto. La serializzazione può comunque cambiare la formattazione. | Prosegue. |
| `sanitized` | HTML e JSON con le azioni eseguite. | Prosegue. |
| `rejected` | Solo JSON con le azioni `reject-url-*` e, se presente, `remote`. | Prosegue e termina con codice 1 se c’è almeno un rifiuto. |
| Errore operativo | Per esempio file illeggibile, timeout, destinazione bloccata o risposta 404. La CLI segnala l’errore su stderr. | Interrompe l’elaborazione con codice 1. I risultati precedenti restano sul disco. |

Una normale esecuzione senza rifiuti restituisce 0. Un errore di sintassi della riga di comando è gestito da Clap. In PowerShell controlla `$LASTEXITCODE` subito dopo il comando. Un argomento inesistente o un TOML non valido possono fermare il programma durante la preparazione, prima del primo risultato.

## Percorso dei dati

```text
CLI  Args::parse → resolve_args → Policy::from_toml oppure Policy::default
                       │
          ┌────────────┴────────────────────┐
          │                                 │
       File / directory               URL diretto o da lista
          │                                 │
       process_html                   sanitise_url
          │                                 │
       read_file                      fetch_url → FetchResult
          │                                 │
          │                           sanitise_fetched
          └─────────────┬───────────────────┘
                        ▼
             sanitise(byte HTML, policy)
                        │
            parser → DOM → regole → report
                        │
               HTML e SanitiseReport
                        │
          aggiunta di remote se c’è un download
                        │
CLI          save_and_print → save_results
```

Il punto di incontro è [`sanitise()`](src/lib.rs). A parità di byte e policy, una pagina scaricata e la sua copia locale attraversano lo stesso motore. I controlli sul download avvengono prima della costruzione del DOM. I metadati remoti vengono aggiunti dopo la sanitizzazione, anche se la policy ha rifiutato la pagina.

### Usare il core da Rust

Le due funzioni restituiscono `Result<(Vec<u8>, SanitiseReport), SanitiseError>`. Il chiamante decide dove salvare i byte. Un rifiuto della policy produce `Ok` con byte vuoti e azioni di rifiuto. Un errore di rete o di codifica produce `Err`.

```rust
use sanitiser_core::{policy::Policy, sanitise, sanitise_url, SanitiseError};
use url::Url;

// Il chiamante esegue questa funzione in un runtime Tokio.
async fn esempio(url: &Url) -> Result<(), SanitiseError> {
    let policy = Policy::default();
    let (locale, _) = sanitise(b"<p>Ciao</p>", &policy)?;
    let (remoto, report) = sanitise_url(url, &policy).await?;

    if report.actions.iter().any(|a| a.rule.starts_with("reject-")) {
        println!("Pagina rifiutata");
    } else {
        println!("Byte in uscita, locale {} e remoto {}", locale.len(), remoto.len());
    }
    Ok(())
}
```

### Mappa dei moduli

| File | Chi lo usa e cosa fa |
|---|---|
| [CLI · cli.rs](../sanitiser-cli/src/cli.rs) | Clap interpreta gli input, `--config` e `--help`. |
| [CLI · main.rs](../sanitiser-cli/src/main.rs) | Risolve gli argomenti, legge il TOML, crea un runtime Tokio a singolo thread e chiama il core. Attende un URL alla volta. |
| [Input · mod.rs](src/input/mod.rs) e [source.rs](src/input/source.rs) | `resolve_args` usa `classify_arg` e `try_parse_url_list` per produrre una lista di `Input::File`, `Directory` o `Url`. `parse_url_list` legge le righe. `display_name` restituisce il percorso o l’indirizzo. |
| [Input · local.rs](src/input/local.rs) | `single_file` e `walk_directory` classificano i percorsi con `AssetKind::from_path`. `read_file` legge i byte. La CLI seleziona gli HTML. |
| [Input · remote.rs](src/input/remote.rs) | `fetch_url` riceve URL e `RemotePolicy`. Restituisce `FetchResult` con corpo, URL finale, status HTTP, tipo dichiarato e byte ricevuti. |
| [API · lib.rs](src/lib.rs) | `sanitise_url` acquisisce il documento. `sanitise_fetched` riusa `sanitise` e sposta i metadati nel report senza duplicare il corpo. |
| [Policy · mod.rs](src/policy/mod.rs) | Riunisce HTML, script, URL e rete. `Policy::from_toml` interpreta testo già letto. `config` è un alias dello stesso modulo. |
| [Parser · html.rs](src/parser/html.rs) | `parse_html` verifica UTF-8 e usa `scraper` per costruire il DOM. `serialize_html` lo converte in byte HTML. Anche XHTML passa dal parser HTML. |
| [Motore · engine.rs](src/sanitizer/engine.rs) | Decide l’ordine delle regole. Riceve byte e policy senza aprire file o connessioni. |
| [Regole · html.rs](src/sanitizer/html.rs) | Modifica elementi e attributi e calcola le posizioni con `element_location`. |
| [Regole · urls.rs](src/sanitizer/urls.rs) | `find_rejections` e `sanitise_urls` condividono l’ispezione degli elementi. `check_url` valuta il singolo indirizzo. |
| [Errori · error.rs](src/error.rs) | `InputError` distingue errori dei percorsi, DNS, HTTP e limiti. `SanitiseError` propaga gli errori di input e UTF-8. |
| [Report · report.rs](src/report.rs) | `SanitiseReport` contiene le azioni e un eventuale `DownloadInfo`. La serializzazione omette `remote` quando è assente. |
| [CLI · output.rs](../sanitiser-cli/src/output.rs) | `remote_path` sceglie i nomi, `is_rejected` riconosce le azioni di rifiuto, `save_results` aggiunge `input` e `status` e scrive i file senza sovrascrivere. |

## Configurazione

Il [manifest del workspace](../Cargo.toml) definisce le dipendenze condivise dal [core](Cargo.toml) e dalla [CLI](../sanitiser-cli/Cargo.toml). Il [lockfile del workspace](../Cargo.lock) fissa le versioni. Il [TOML di esempio](../policy.example.toml) si applica solo passando `--config`. Le chiavi omesse mantengono i valori predefiniti. Chiavi sconosciute e tipi errati sono rifiutati.

### Fasi 1 e 2 · Regole HTML e script

In [`HtmlPolicy`](src/policy/html.rs) le quattro opzioni sono indipendenti e attive per impostazione predefinita.

| Chiave in `[html]` | Effetto se attiva |
|---|---|
| `remove_iframes` | Elimina gli iframe, salvo le eccezioni ammesse per origine. Un iframe con `srcdoc` non beneficia dell’eccezione. |
| `remove_objects` | Elimina `object` ed `embed` con le rispettive sottostrutture, salvo origine autorizzata. |
| `remove_event_handlers` | Rimuove attributi come `onclick` e `onerror`, anche dagli script autorizzati. |
| `remove_meta_refresh` | Elimina i meta che chiedono al browser di ricaricare la pagina o cambiare destinazione. |

In [`ScriptPolicy`](src/policy/scripts.rs) entrambe le liste sono inizialmente vuote. Il motore elimina tutti gli script. `allowed_sources` confronta l’URL HTTP/HTTPS assoluto normalizzato, inclusi percorso e query. `allowed_inline` richiede una corrispondenza esatta del testo, inclusi gli spazi. Gli script SVG non sono autorizzabili con queste liste.

```toml
[scripts]
allowed_inline = ["window.appReady = true;"]
```

Questa configurazione può conservare `<script>window.appReady = true;</script>`. Un secondo script con `window.altro = true;` viene eliminato. Il core non esegue il codice e non analizza il file JS esterno autorizzato.

### Fase 3 · URL dentro la pagina

Il motore segue quest’ordine.

1. Costruisce il DOM e cerca gli URL con azione `reject` **prima di qualsiasi rimozione**. Anche un iframe destinato a scomparire può causare un rifiuto.
2. Elimina i contenitori selezionati con `remove_embedded_elements`. Se un `object` rimosso contiene un iframe, il report registra il sottoalbero una sola volta.
3. `remove_srcdoc` elimina sempre l’HTML incorporato negli iframe rimasti. Con `remove_iframes = false` l’iframe può sopravvivere con il suo `src`.
4. Applica le regole sugli eventi, sugli script e sul meta refresh. Poi controlla gli URL rimasti e serializza il risultato.

Il controllo copre anche `action` dei moduli, `ping`, `srcset`, riferimenti SVG, stili inline e blocchi `<style>`, inclusi `url()` e `@import`. Un indirizzo relativo come `/guida` può restare nel documento. Un riferimento `//host/percorso` ha un host che può essere controllato. La fase 3 non trasforma i riferimenti relativi in copie locali.

| Chiave in [`[urls]`](src/policy/urls.rs) | Valore predefinito e utilizzo |
|---|---|
| `allowed_schemes`, `scheme_action` | `http`, `https`, `mailto`. Uno schema vietato come `javascript` o `data` comporta `remove`. |
| `malware_domains`, `malware_action` | Lista vuota, azione `warn`. Il confronto include i sottodomini. |
| `tracker_domains`, `tracker_action` | Lista vuota, azione `remove`. Non viene consultato un servizio esterno. |
| `detect_homographs`, `homograph_action` | `true` e `warn`. Il controllo dei nomi internazionalizzati è euristico. |
| `trusted_origins` | Lista vuota. Le eccezioni per iframe, object ed embed confrontano schema, host e porta effettiva. |
| `rewrite_to` | `about:blank#blocked`. Destinazione sostitutiva per `rewrite`. |

**Esempio.** Metti in `regole.toml` le righe seguenti e in `offerta.html` il link `<a href="https://tracker.example/x">Offerta</a>`. Esegui `cargo run -- --config regole.toml offerta.html`.

```toml
[urls]
tracker_domains = ["tracker.example"]
tracker_action = "rewrite"
```

- Con `rewrite` ottieni `<a href="about:blank#blocked">Offerta</a>`.
- Con `remove` ottieni `<a>Offerta</a>`.
- Con `warn` l’elemento viene sostituito da un avviso. Nei CSS il motore interviene sul riferimento senza aggiungere un messaggio visibile.
- Con `reject` ottieni solo `offerta.json`. Il resto della pagina viene trattenuto.

Quando più regole URL segnalano lo stesso riferimento, prevale `reject`, poi `warn`, `remove` e infine `rewrite`. Il contesto conta. Uno script il cui URL viene bloccato si elimina interamente per evitare che diventi uno script inline.

### Fase 4 · Download della pagina principale

[`RemotePolicy`](src/policy/remote.rs) definisce i limiti **per singolo documento**. `[urls]` regola i riferimenti trovati nel DOM. Per esempio, autorizzare `mailto` nei link non abilita richieste di rete con questo schema. Le liste di domini nel DOM non costituiscono un filtro sull’URL iniziale di download.

| Chiave in `[remote]` | Default | Cosa misura |
|---|---:|---|
| `timeout_secs` | 10 | Secondi complessivi, inclusi DNS, connessioni, redirect e lettura del corpo. |
| `connect_timeout_secs` | 5 | Secondi per stabilire la connessione. Rimane valido il limite complessivo. |
| `max_redirects` | 5 | Numero massimo di redirect seguiti. Con 0 il primo redirect interrompe il download. |
| `max_requests` | 20 | Richiesta iniziale più quelle dovute ai redirect. Un valore di 1 consente soltanto la prima richiesta. |
| `max_response_bytes` | 10 000 000 | Dimensione massima del corpo finale, verificata a ogni blocco ricevuto. |

Solo `max_redirects` accetta zero. Ad esempio, con `max_requests = 2` il client può seguire un solo redirect anche se `max_redirects = 5`. Il limite viene riapplicato da capo per ogni voce di una lista.

**Prima della connessione.** `request` accetta HTTP e HTTPS, esclude credenziali nell’URL e nomi localhost, risolve il nome e controlla tutti gli indirizzi ottenuti con `is_public_ip`. Se anche uno è vietato, la richiesta si ferma. Il client usa gli indirizzi verificati per connettersi, conserva il nome per TLS e disabilita i proxy e i tentativi automatici. Questi controlli limitano le richieste indesiderate verso servizi interni (SSRF).

**Durante i redirect.** `fetch_with` gestisce i codici 301, 302, 303, 307 e 308. Interpreta `Location` rispetto all’URL corrente e verifica di nuovo la destinazione. Il timer complessivo non riparte. Un redirect HTTP avviene prima del parsing. Un meta refresh è un elemento del documento e viene trattato dalle regole HTML.

**Alla risposta finale.** `read_response` richiede una risposta 2xx e un solo `Content-Type` ammesso, `text/html` oppure `application/xhtml+xml`, anche con parametri. Conta i byte effettivamente letti senza affidarsi a `Content-Length`. Il parser richiede comunque UTF-8. Non viene fatta una conversione automatica del charset.

### Come riconosciamo un file binario

Immagina che un URL restituisca `200 OK` e `Content-Type: text/html`. Il corpo inizia con `%PDF-1.7`. Lo stato HTTP indica che il server ha risposto con successo, ma quei primi caratteri corrispondono alla firma di un PDF. La CLI segnala `Content-Type dichiarato text/html incompatibile con i byte ricevuti (application/pdf)`. Per questo URL **non crea né HTML né JSON**. Termina con codice 1, lascia sul disco gli eventuali risultati precedenti e non passa alla voce successiva della lista.

Il controllo è in [`read_response` e `sniff_binary`](src/input/remote.rs). Si applica alla pagina principale remota con qualunque policy, senza nuove opzioni TOML. I file locali seguono il percorso di prima.

1. Se il server dichiara direttamente `application/pdf`, `read_response` restituisce `UnsupportedContentType` già al controllo degli header. Anche un tipo assente o duplicato produce questo errore.
2. Se dichiara HTML o XHTML, il client legge il corpo rispettando `max_response_bytes`. Se supera il limite, prevale `ResponseTooLarge`. A lettura conclusa la firma è disponibile anche se il server ha inviato `%P` e `DF-1.7` in due blocchi distinti.
3. `sniff_binary` esamina al massimo i primi **1 445 byte** del corpo già in memoria. Per confrontare le firme salta l’eventuale marcatore UTF-8 iniziale (`EF BB BF`, detto BOM) e gli spazi ASCII iniziali. Lascia i byte originali intatti. Una corrispondenza produce `ContentTypeMismatch` con il tipo dichiarato e quello ipotizzato.
4. Se il controllo passa, `fetch_url` restituisce `FetchResult`. `sanitise_url` passa i byte a `sanitise`, che controlla UTF-8 e applica le regole esistenti. Se una regola impone `reject`, la CLI salva **solo il JSON** con `status` uguale a `rejected` e continua con il prossimo input.

La tabella riporta i byte in esadecimale. Nel codice Rust `b"PK\x03\x04"` indica i due caratteri ASCII `P` e `K` seguiti dai byte `03` e `04`.

| Byte iniziali | Significato | Tipo segnalato |
|---|---|---|
| `25 50 44 46 2D` | `%PDF-` seguito normalmente dalla versione | `application/pdf` |
| `89 50 4E 47 0D 0A 1A 0A` | Firma completa PNG, comprese le lettere `PNG` | `image/png` |
| `FF D8 FF` | Inizio JPEG e primo byte del marcatore seguente | `image/jpeg` |
| `47 49 46 38 37 61` o `47 49 46 38 39 61` | `GIF87a` o `GIF89a` | `image/gif` |
| `50 4B 03 04` | `PK` e intestazione di una voce ZIP | `application/zip` |
| `50 4B 05 06` | Fine archivio a inizio file, tipica di uno ZIP vuoto | `application/zip` |
| `50 4B 07 08` | Possibile inizio di uno ZIP multivolume | `application/zip` |
| `4D 5A` | `MZ`, intestazione DOS presente anche negli eseguibili Windows | `application/x-msdownload` |

Se nessuna firma coincide, il client cerca nell’intero campione i byte di controllo `00–08`, `0B`, `0E–1A` e `1C–1F`. Se ne trova uno segnala dati binari generici (`application/octet-stream`). Tabulazioni, ritorni a capo e salti pagina restano ammessi. La dimensione del campione e gli intervalli si basano sullo [standard WHATWG MIME Sniffing](https://mimesniff.spec.whatwg.org/).

**Limiti.** Il controllo riconosce alcuni indizi di dati binari. Un frammento come `<p>Il PDF inizia con %PDF-</p>` passa perché la firma è dentro il testo. Un testo che inizia proprio con `MZ` può invece essere bloccato per errore. Un formato sconosciuto senza byte di controllo nel campione può passare. Il controllo non certifica la validità dell’HTML e non esegue una scansione antivirus.

### Se il comando si ferma

| Sintomo | Primo controllo |
|---|---|
| Destinazione non consentita | Controlla host, credenziali e destinazioni dei redirect. Anche il server HTTP locale è bloccato dall’API pubblica. |
| Troppi redirect o troppe richieste | Conta anche la prima richiesta. Controlla se il server continua a rinviare alla stessa pagina. |
| Timeout o risposta troppo grande | Confronta la durata e i byte del documento con `[remote]`. Un download interrotto non passa al motore. |
| Tipo non ammesso | Verifica che il server restituisca un solo header HTML ammesso. Un errore HTTP, per esempio 503, viene segnalato prima del tipo. |
| Tipo incompatibile con i byte ricevuti | Confronta il tipo dichiarato con la firma nella tabella. Verifica che l’URL finale punti alla pagina e non al download di un allegato. |
| Solo JSON | Leggi `status`. Se è `rejected`, consulta `actions` per trovare la regola e il frammento che hanno causato il rifiuto. |
| File già esistente | Per gli input locali verifica entrambi i nomi di uscita. Per gli URL controlla il suffisso mostrato nel terminale. |

## Test e verifiche

Dalla radice del repository entra in `web_sanitiser/`. I comandi usano il [lockfile](../Cargo.lock) del workspace. Per il primo avvio Cargo può dover scaricare le dipendenze.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

La suite ordinaria usa socket locali su porte assegnate dal sistema. Il server di prova in [input/remote/tests.rs](src/input/remote/tests.rs) invia risposte HTTP definite nel test. Solo il percorso interno di prova autorizza il socket specifico. L’API pubblica continua a rifiutare il loopback.

Per ripetere solo le cinque prove sul formato esegui `cargo test --locked -p sanitiser-core --lib sniff`. Verificano le firme con un header HTML ingannevole, il PDF diviso fra due blocchi XHTML, i byte di controllo al confine del campione, un frammento HTML con BOM e citazioni e i testi brevi con firme incomplete. Il risultato atteso è `5 passed`. Non servono siti esterni o modifiche alla configurazione.

Due test con `#[ignore]` contattano davvero `https://example.com/`. Servono per verificare il percorso pubblico completo e dipendono da rete, TLS e disponibilità del sito. Per eseguire anche questi test usa il primo comando seguente. Il secondo esegue soltanto le due prove esterne.

```powershell
cargo test --workspace --locked -- --include-ignored
cargo test --workspace --locked -- --ignored
```

### Dove cercare una regressione

| Suite | Cosa copre |
|---|---|
| [Policy](src/policy/tests.rs) | Valori omessi, file di esempio, domini e origini, limiti validi e non validi. |
| [Input](src/input/source/tests.rs) e [parser](src/parser/html/tests.rs) | Riconoscimento liste, righe miste, UTF-8, DOM e serializzazione. |
| [HTML](src/sanitizer/html/tests.rs) e [URL](src/sanitizer/urls/tests.rs) | Regole HTML, sorgenti autorizzate, schemi, IDN, CSS, SVG, azioni URL e seconda sanitizzazione. |
| [Pipeline locale](tests/pipeline.rs) | Interazioni tra regole, `srcdoc`, eccezioni per origine e report. |
| [Client HTTP](src/input/remote/tests.rs) | Byte e metadati, corpo incompleto, timeout anche dopo l’inizio della risposta, 404/503, redirect, IP, MIME, limiti esatti, lettura a blocchi, rifiuto e confronto con la pipeline locale. |
| [API remota](tests/remote.rs) | Nessuna connessione alla destinazione vietata, espansione ordinata della lista con duplicati e prova HTTPS pubblica. |
| [Output](../sanitiser-cli/src/output.rs) e [CLI](../sanitiser-cli/tests/cli.rs) | File generati, collisioni, messaggi, exit code, rifiuto con prosecuzione del lotto, arresto per errore e lotto misto reale. |

Alla verifica di fase 4 sono passati **98 test ordinari e 2 prove HTTPS**. Dei 64 test della fase 3, 63 sono invariati. Il vecchio `recognizes_urls_and_url_lists_without_downloading` richiedeva che il download fosse indisponibile. È stato sostituito da `rejects_blocked_urls_directly_and_from_lists`. I casi positivi sono coperti dalla prova pubblica della libreria e dal lotto misto della CLI.

## Lavoro rimanente

1. **Fase 5.** Raccogliere le risorse autorizzate, risolvere i percorsi rispetto alla base corretta, evitare duplicati e cicli e condividere i limiti di profondità, byte e richieste fra le sottorisorse.
2. **Fase 6.** Definire ed eseguire il lavoro concorrente e aggregare i risultati. La presenza di Tokio oggi consente l’I/O asincrono, ma il ciclo della CLI resta sequenziale.
3. **Fasi 7–9.** Completare le opzioni della CLI, predisporre un corpus con risultati attesi e misurare correttezza, latenza, memoria e scalabilità come richiesto dalla consegna.
