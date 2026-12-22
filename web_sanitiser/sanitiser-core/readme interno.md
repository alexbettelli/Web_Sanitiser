# Web Sanitiser — Guida interna

## A che punto è il progetto

Web Sanitiser elabora pagine HTML locali e produce una copia della pagina e un
report delle modifiche. Chi lo usa può scegliere quali regole applicare tramite
una **policy**, cioè un insieme di impostazioni che il programma consulta durante
l'elaborazione. Si può quindi cambiare il comportamento senza ricompilare Rust.

### Quali input accetta la CLI?

Si possono passare più percorsi nello stesso comando. La CLI li elabora in
sequenza e si ferma al primo errore. I risultati già salvati restano disponibili.

- **File HTML** (`.html`, `.htm`, `.xhtml`). Il programma legge il contenuto
  in UTF-8. Se si indica direttamente un file di tipo diverso, la CLI segnala
  l'errore per evitare che un input esplicito venga ignorato in silenzio.
- **Directory**. La scansione visita anche le sottocartelle. In un sito è normale
  trovare CSS, immagini e JavaScript accanto alle pagine, quindi la CLI seleziona
  solo gli HTML. Esclude anche i nomi che terminano in `.cleaned.html` per evitare
  di elaborare di nuovo le copie prodotte dal programma.
- **URL HTTP/HTTPS e liste di URL**. Il programma li riconosce, ma si ferma
  segnalando che il download e l'elaborazione remota sono ancora da implementare.

### Come si sceglie la configurazione?

Gli esempi si eseguono dalla cartella `web_sanitiser/`. Sostituire `pagina.html`
con il percorso di un file esistente. I due comandi sono alternativi perché
scrivono gli stessi file di output.

**Configurazione predefinita**

```powershell
cargo run -- pagina.html
```

Senza `--config`, la CLI chiama `Policy::default()`. I valori sono definiti
in [policy/mod.rs](src/policy/mod.rs). Non serve preparare alcun file e la presenza di
`policy.example.toml` nella cartella non cambia il risultato. Il programma rimuove
iframe, object, attributi evento, meta refresh e tutti gli script. In questo modo chi avvia
il programma per la prima volta deve autorizzare esplicitamente gli script che
vuole conservare.

**Configurazione personalizzata**

```powershell
cargo run -- --config policy.example.toml pagina.html
```

Dopo `--config` si indica il percorso di un file di testo già scritto in formato
**TOML**. Si può usare [policy.example.toml](../policy.example.toml) oppure
preparare un proprio file. La CLI lo legge una sola volta e passa il testo a
`Policy::from_toml()`. Tutti gli input dello stesso comando, comprese le pagine
nelle sottocartelle, ricevono così le stesse regole.

La consegna richiede che le regole siano configurabili da file e lascia libera
la scelta del formato. Abbiamo scelto TOML perché permette di raggruppare le
opzioni in sezioni, commentarle accanto ai valori ed esprimere direttamente
booleani e liste. In Rust, `toml` e Serde traducono questi valori nelle strutture
`HtmlPolicy` e `ScriptPolicy`. La CLI attuale non supporta XML.

Se il file indicato è illeggibile, la sintassi è errata, un valore ha il tipo
sbagliato o una chiave è sconosciuta, la CLI segnala l'errore prima di creare
output. Questo evita che un refuso faccia applicare regole diverse da quelle
richieste senza avvertire l'utente.

### Quali regole si possono configurare?

| Sezione | Chiave | Valore predefinito | Effetto |
|---|---|---|---|
| `[html]` | `remove_event_handlers` | `true` | Rimuove gli attributi il cui nome inizia con `on`, come `onclick` e `onerror`, indipendentemente dal codice contenuto. |
| `[html]` | `remove_iframes` | `true` | Elimina gli iframe, anche con srcdoc o senza src. |
| `[html]` | `remove_objects` | `true` | Elimina gli object insieme al contenuto alternativo, anche senza data. |
| `[urls]` | `trusted_origins` | `[]` | Eccezioni alla rimozione di iframe e object per schema, host e porta. |
| `remove_meta_refresh` | `true` | Rimuove i tag meta che chiedono al browser di ricaricare la pagina o di reindirizzare il visitatore. |
| `[scripts]` | `allowed_sources` | `[]` | Autorizza script HTML esterni per URL HTTP/HTTPS assoluto. Confronta l'intero URL normalizzato, inclusi percorso e query, senza scaricare il file. |
| `[scripts]` | `allowed_inline` | `[]` | Autorizza script HTML incorporati solo se il testo nel DOM coincide con una voce della lista, spazi compresi. |

**Le opzioni omesse mantengono il valore predefinito.** Per conservare i meta
refresh lasciando attive tutte le altre rimozioni basta un file con queste righe.

```toml
[html]
remove_meta_refresh = false
```

Il motore rimuove prima i contenitori selezionati. Se un object contiene un iframe
e sono attive entrambe le regole, il JSON registra solo `remove-object` con tutto
il frammento originale. Se si conserva l'object, il motore può ancora rimuovere
l'iframe e registrare `remove-iframe`. Disattivare una regola permette di conservare
il relativo elemento senza verificare l'origine.
Con la rimozione attiva, `trusted_origins = ["https://video.example"]` nella
sezione `[urls]` conserva gli iframe con `src` e gli object con `data` di quella
origine. Il percorso può cambiare. URL relativi, mancanti o non validi non
fanno eccezione. Gli iframe con `srcdoc` vengono rimossi anche se indicano
un `src` attendibile, perché il browser usa il contenuto incorporato.

Le quattro opzioni HTML sono indipendenti. Impostando `remove_event_handlers = false`
si possono conservare attributi che eseguono JavaScript anche quando le liste
degli script sono vuote. Queste liste riguardano solo gli elementi `<script>`.

Il file di esempio incluso nel progetto mostra un altro caso. Autorizza un URL
esterno e il testo inline `window.appReady = true;`. Su una pagina con questi
due elementi si può osservare la differenza tra le due modalità.

```html
<script>window.appReady = true;</script>
<script>window.altro = true;</script>
```

Senza `--config` vengono rimossi entrambi gli script. Con `--config policy.example.toml`
rimane il primo e il report registra solo la rimozione del secondo.

### Come viene elaborata una pagina?

La CLI gestisce i percorsi e i file. Il core riceve i byte della pagina e la
policy e restituisce l'HTML elaborato insieme alle azioni effettuate. Questa
separazione permette di riutilizzare la libreria anche in un programma che ha
già il contenuto HTML in memoria.

1. Il core verifica la codifica UTF-8 e usa il parser HTML per costruire il
   **DOM**, la rappresentazione ad albero della pagina. Lavorare sul DOM permette
   di distinguere gli elementi, i loro attributi e il testo visibile.
2. Dopo iframe e object, il motore applica nell'ordine le regole sugli attributi evento, sugli script
   e sui meta refresh. Per esempio, da `<button onclick="saluta()">Ciao</button>`
   può rimuovere il solo attributo e conservare il pulsante con il testo.
3. Il core registra le modifiche e riconverte l'albero in HTML. Il parser può
   normalizzare la struttura della pagina, quindi la formattazione può cambiare
   anche quando nessuna regola ha rimosso contenuti.

### Dove finiscono i risultati?

Per ogni `pagina.html` la CLI salva due file **accanto all'originale**.
Questo mantiene i risultati nella rispettiva sottocartella anche quando il sito
contiene più pagine con lo stesso nome.

- `pagina.cleaned.html` contiene la pagina elaborata. L'originale resta invariato
  e si può confrontare con il risultato.
- `pagina.json` riporta il percorso di input, lo stato e le azioni. Per ogni
  modifica indica la regola, la posizione nel DOM, il frammento originale e la
  sostituzione. Lo stato `clean` indica zero modifiche con la policy scelta.
  Lo stato `sanitized` indica che almeno una regola è intervenuta.

Se uno dei due output esiste già, la CLI si ferma senza sovrascriverlo.
Per confrontare due configurazioni sullo stesso documento, usare due copie
dell'originale con nomi diversi.

## Struttura attuale del progetto

L'albero parte dalla cartella `Web_Sanitiser/`. Rappresenta i file presenti
oggi; `.git/` e `target/` sono esclusi perché contengono rispettivamente la
cronologia Git e gli artefatti di compilazione.

```text
Web_Sanitiser/
├── README.md
├── final_project.pdf
└── web_sanitiser/
    ├── .gitignore
    ├── Cargo.toml
    ├── Cargo.lock
    ├── policy.example.toml
    ├── sanitiser-core/
    │   ├── Cargo.toml
    │   ├── Cargo.lock
    │   ├── readme interno.md
    │   ├── src/
    │   │   ├── lib.rs
    │   │   ├── policy/
    │   │   │   ├── mod.rs
    │   │   │   ├── html.rs
    │   │   │   ├── scripts.rs
    │   │   │   ├── urls.rs
    │   │   │   └── tests.rs
    │   │   ├── error.rs
    │   │   ├── report.rs
    │   │   ├── input/
    │   │   │   ├── mod.rs
    │   │   │   ├── source.rs
    │   │   │   ├── local.rs
    │   │   │   └── remote.rs
    │   │   ├── parser/
    │   │   │   ├── mod.rs
    │   │   │   └── html.rs
    │   │   └── sanitizer/
    │   │       ├── mod.rs
    │   │       ├── engine.rs
    │   │       └── html.rs
    │   └── tests/
    │       └── pipeline.rs
    └── sanitiser-cli/
        ├── Cargo.toml
        ├── Cargo.lock
        ├── src/
        │   ├── main.rs
        │   ├── cli.rs
        │   └── output.rs
        └── tests/
            └── cli.rs
```

Le sezioni seguenti seguono le cartelle di questo albero. I percorsi del core
sono relativi alla cartella che contiene questo documento; quelli della CLI
partono da `../sanitiser-cli/`.

Per leggere i tipi nelle tabelle:

- `&[u8]` indica i byte del contenuto, non il percorso del file.
- `&Path` indica un percorso; `PathBuf` è un percorso posseduto e restituibile.
- `Html` è il DOM; `&mut Html` permette di modificare direttamente il DOM ricevuto.
- `Result<T, E>` restituisce `Ok(T)` oppure `Err(E)`. `InputResult<T>`
  equivale a `Result<T, InputError>`.
- `Option<T>` restituisce `Some(T)` oppure `None`; `Vec<T>` è un vettore di valori.
- Le funzioni indicate come **private** servono alle altre funzioni del modulo;
  non sono punti di ingresso per i programmi che usano la libreria.

## File di configurazione e documentazione

Questi file non definiscono funzioni Rust.

| File nell'albero | Contenuto e ruolo |
|---|---|
| `README.md` esterno | Obiettivi, requisiti, architettura proposta e fasi del progetto. |
| `final_project.pdf` | Documento della consegna del progetto. |
| `web_sanitiser/.gitignore` | File e cartelle esclusi dal versionamento, fra cui gli artefatti di compilazione. |
| `web_sanitiser/Cargo.toml` | Definisce il workspace, le due crate e le versioni condivise delle dipendenze. |
| `web_sanitiser/Cargo.lock` | Fissa le versioni delle dipendenze usate dai comandi eseguiti nel workspace. |
| `sanitiser-core/Cargo.toml` | Configura la libreria `sanitiser-core` e le sue dipendenze. |
| `sanitiser-cli/Cargo.toml` | Configura il programma `web-sanitizer` e la dipendenza dal core. |
| I due `Cargo.lock` nelle cartelle delle crate | Lockfile presenti nelle singole cartelle; per i comandi del workspace viene usato quello in `web_sanitiser/`. |
| `web_sanitiser/policy.example.toml` | Esempio di regole HTML e allow-list degli script. Si carica con `--config policy.example.toml`. |
| `sanitiser-core/readme interno.md` | Questo documento: stato attuale e mappa dei file e delle funzioni. |

## Libreria: `sanitiser-core/src/`

### [lib.rs](src/lib.rs)

Espone i moduli pubblici e il punto di ingresso della libreria.
Rende disponibili anche `SanitiseError` e `SanitiseReport` alla radice della crate.

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `sanitise` | `input: &[u8]`, `policy: &Policy` | Passa HTML e policy al motore interno. Il chiamante si occupa di leggere e salvare i file. | `Result<(Vec<u8>, SanitiseReport), SanitiseError>`: byte HTML elaborati e report, oppure un errore. |

### [policy/mod.rs](src/policy/mod.rs)

`Policy` riunisce [HtmlPolicy](src/policy/html.rs), [ScriptPolicy](src/policy/scripts.rs) e [UrlPolicy](src/policy/urls.rs). Il modulo `policy` è disponibile anche come `config` per mantenere validi gli import esistenti. Nella sezione `[html]`, le quattro regole valgono tutte `true` per impostazione predefinita. Con `false` si disattiva solo la rimozione corrispondente e il report omette quella azione.
`ScriptPolicy` contiene due `Vec<String>`: gli URL esterni autorizzati e i
contenuti inline autorizzati. Il valore predefinito ha entrambe le liste vuote.

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `Policy::from_toml` | `input: &str`, testo TOML già letto | Deserializza il testo nella policy; rifiuta sintassi, tipi e campi sconosciuti non validi. Non apre file. | `Result<Policy, toml::de::Error>`. |
| `ScriptPolicy::allows_source` | `&self`, `source: &str` | Verifica un URL di script rispetto alla lista degli URL completi normalizzati, inclusi percorso e query. Non scarica lo script. | `bool`: URL autorizzato oppure no. |
| `ScriptPolicy::allows_inline` | `&self`, `content: &str` | Confronta il contenuto con le voci inline esatte; anche gli spazi contano. | `bool`. |
| `parse_http_url` — interna alla crate | `value: &str` | Interpreta URL con forma esplicita `://` e accetta soltanto HTTP/HTTPS senza credenziali. | `Option<Url>`: URL accettato oppure `None`. |

`Policy::default()` e `ScriptPolicy::default()` sono generati da `derive(Default)`:
non sono funzioni scritte manualmente. Senza autorizzazioni la regola sugli
script rimuove tutti gli script.

### [error.rs](src/error.rs)

Non contiene funzioni scritte manualmente. Definisce i tipi degli errori:

| Tipo | Ruolo |
|---|---|
| `SanitiseError` | Errore pubblico del core: può contenere un `InputError` oppure `InvalidUtf8`. |
| `InputError` | Errori di percorso, lettura, scansione delle directory e interpretazione degli input. Contiene anche varianti previste per il fetching remoto, che oggi non è implementato. |
| `InputResult<T>` | Alias di `Result<T, InputError>`, usato dalle funzioni del modulo di input. |

Le conversioni e i messaggi degli errori sono generati dagli attributi di `thiserror`.

### [report.rs](src/report.rs)

Non contiene funzioni scritte manualmente. Definisce il risultato delle regole:

| Struttura | Campi e significato |
|---|---|
| `SanitiseReport` | `actions: Vec<SanitiseAction>`, elenco delle modifiche. `SanitiseReport::default()`, generato da `derive`, crea un elenco vuoto. |
| `SanitiseAction` | `rule: String`, regola applicata; `location: String`, posizione nel DOM; `original_fragment: String`, frammento prima della modifica; `replacement: String`, sostituzione. |

Entrambe sono serializzabili tramite `serde`. Nelle rimozioni attuali
`replacement` è una stringa vuota. I campi JSON `input` e `status` vengono
aggiunti dalla CLI durante il salvataggio, non fanno parte di `SanitiseReport`.

## Input: `sanitiser-core/src/input/`

### [mod.rs](src/input/mod.rs)

Non definisce funzioni. Collega i moduli `local`, `source` e `remote` e
riesporta `Input`, `LocalFile`, `AssetKind` e le funzioni pubbliche di input.
`remote` resta interno al modulo.

### [source.rs](src/input/source.rs)

Definisce `Input` con le varianti `File(PathBuf)`, `Directory(PathBuf)`
e `Url(Url)`. Questo file riconosce gli input; non esegue la sanitizzazione.

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `Input::display_name` | `&self`, un input già riconosciuto | Produce una rappresentazione leggibile del percorso o dell'URL. | `String`. |
| `resolve_args` | Un iteratore di argomenti convertibili in `&str`, ad esempio `&Vec<String>` | Classifica ogni argomento, espande le liste di URL e concatena gli input. Rifiuta un risultato vuoto. | `InputResult<Vec<Input>>`. |
| `classify_arg` — privata | `raw: &str`, un argomento | Riconosce un URL HTTP/HTTPS diretto oppure un percorso; distingue file, directory e liste di URL. | `InputResult<Vec<Input>>`, perché un argomento può produrre più URL. |
| `try_parse_url_list` — privata | `path: &Path` | Apre il file e passa un lettore bufferizzato a `parse_url_list`. Aggiunge il percorso agli errori di lettura. | `InputResult<Option<Vec<Url>>>`. |
| `parse_url_list` — privata | `reader: impl BufRead`, una sorgente leggibile per righe | Ignora righe vuote e commenti, valida gli URL e si ferma alla prima riga incompatibile. Il contenuto non UTF-8 ricade su file normale. | `io::Result<Option<Vec<Url>>>`. `Some` indica una lista non vuota; `None` indica un file normale. |
| `is_supported_scheme` — privata | `url: &Url` | Controlla che lo schema sia `http` o `https`. | `bool`. |

Il riconoscimento delle liste dipende dal contenuto, indipendentemente
dall'estensione. La lettura per righe evita normalmente di leggere tutto un
HTML durante la classificazione; un HTML minificato su una sola riga viene
ancora letto integralmente e poi riletto per l'elaborazione.

### [local.rs](src/input/local.rs)

Definisce `AssetKind` (`Html`, `Css`, `JavaScript`, `Image`, `Other`) e
`LocalFile`, che contiene `absolute_path`, `relative_path` e `kind`.
Il campo `absolute_path` conserva il percorso effettivo usato per l'accesso:
non viene necessariamente convertito in un percorso assoluto.

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `AssetKind::from_path` | `path: &Path` | Deduce il tipo dall'estensione, ignorando il caso; non verifica il contenuto o il MIME. | `AssetKind`. |
| `read_file` | `path: &Path` | Legge i byte grezzi di un file, senza parsing e senza limiti di dimensione. | `InputResult<Vec<u8>>`. |
| `single_file` | `path: &Path` | Verifica che il percorso sia un file e prepara percorso, nome relativo e tipo. | `InputResult<LocalFile>`. |
| `walk_directory` | `root: &Path` | Scansiona ricorsivamente la directory, ignora elementi nascosti e non segue i symlink; ordina i risultati per percorso relativo. | `InputResult<Vec<LocalFile>>`. |

### [remote.rs](src/input/remote.rs)

Contiene soltanto un commento sulle responsabilità future del fetching.
Non ci sono funzioni implementate: timeout, redirect, download e relativi
limiti non sono operativi.

## Parser: `sanitiser-core/src/parser/`

### [mod.rs](src/parser/mod.rs)

Non definisce funzioni. Espone il modulo `html`.

### [html.rs](src/parser/html.rs)

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `parse_html` | `input: &[u8]`, contenuto HTML come byte | Verifica UTF-8 e usa il parser HTML5 di `scraper` per costruire il DOM. Può recuperare errori strutturali dell'HTML. Non applica regole. | `Result<Html, Utf8Error>`. |
| `serialize_html` | `document: &Html` | Converte il DOM corrente in HTML UTF-8. Può cambiare la formattazione rispetto all'input. | `Vec<u8>`, i byte HTML risultanti. |

## Motore e regole: `sanitiser-core/src/sanitizer/`

### [mod.rs](src/sanitizer/mod.rs)

Non definisce funzioni. Espone `html`; rende `engine` accessibile soltanto
all'interno della crate.

### [engine.rs](src/sanitizer/engine.rs)

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `sanitise` — interna alla crate | `input: &[u8]`, `policy: &Policy` | Costruisce il DOM, applica le regole per iframe e object, rimuove gli event handler, applica la policy degli script, rimuove i meta refresh, raccoglie le azioni e serializza il DOM. | `Result<(Vec<u8>, SanitiseReport), SanitiseError>`. |

È l'implementazione a cui delega la funzione pubblica omonima in `lib.rs`.
Un input non UTF-8 produce `SanitiseError::InvalidUtf8`; il motore non accede
al filesystem e non effettua richieste di rete.

### [html.rs](src/sanitizer/html.rs)

Le tre regole modificano direttamente il DOM ricevuto. Restituiscono le
azioni effettuate, non un nuovo documento.

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `remove_event_handlers` | `document: &mut Html` | Elimina gli attributi con prefisso `on`, ignorando il caso, e registra una modifica per ciascuno. | `Vec<SanitiseAction>`. |
| `remove_disallowed_scripts` | `document: &mut Html`, `policy: &ScriptPolicy` | Rimuove gli script non autorizzati e il loro contenuto. Verifica gli esterni tramite `src` e gli inline tramite il testo; rimuove gli script non HTML, come SVG. | `Vec<SanitiseAction>`. |
| `remove_embedded_elements` | `document: &mut Html`, `policy: &Policy` | Scollega i sottoalberi iframe e object selezionati dalla policy. | `Vec<SanitiseAction>`. |
| `remove_meta_refresh` | `document: &mut Html` | Rimuove tutti i meta refresh HTML, sia di ricaricamento sia di reindirizzamento, senza interpretare il ritardo o l'URL. | `Vec<SanitiseAction>`. |
| `is_meta_refresh` — privata | `element: ElementRef` | Riconosce un meta HTML con `http-equiv` uguale a `refresh`, ignorando caso e spazi ASCII esterni. | `bool`. |
| `is_script` — privata | `element: ElementRef` | Riconosce il nome locale `script`, anche in namespace diversi da HTML. | `bool`. |
| `is_allowed_script` — privata | `element: ElementRef`, `policy: &ScriptPolicy` | Verifica namespace HTML e autorizzazione tramite `allows_source` oppure `allows_inline`. | `bool`. |
| `is_event_handler` — privata | `name: &str` | Controlla se il nome di un attributo inizia con `on`, ignorando il caso. | `bool`. |
| `element_location` — privata | `element: ElementRef` | Costruisce il percorso del nodo con indici tra fratelli dello stesso tipo, per esempio `/html[1]/body[1]/button[2]`. | `String`. |

Nessuna di queste funzioni scarica o esegue JavaScript. I frammenti nel
report derivano dal DOM e possono differire dalla formattazione del file originale.

## Programma da terminale: `sanitiser-cli/src/`

### [main.rs](../sanitiser-cli/src/main.rs)

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `main` | Nessun parametro Rust esplicito; legge gli argomenti tramite `Args::parse()` | Risolve gli input, carica la policy indicata o usa quella predefinita e, per ogni file HTML, chiama `single_file`, `read_file`, `sanitise` e `save_results`. Mostra le azioni e i percorsi degli output. | `anyhow::Result<()>`: `Ok(())` al termine, oppure un errore contestualizzato. |

I file sono elaborati in sequenza e il primo errore interrompe il batch.
Per le directory, `walk_directory` raccoglie i percorsi e `process_html`
elabora ogni HTML selezionato. Gli URL vengono riconosciuti ma non scaricati.

### [cli.rs](../sanitiser-cli/src/cli.rs)

Definisce `Args` con il campo `inputs: Vec<String>`, obbligatorio.
Non contiene funzioni scritte manualmente.

`Args::parse()` viene generata da `derive(clap::Parser)`: legge gli
argomenti del processo e restituisce `Args`. Per `--help` mostra la guida;
se mancano gli input o gli argomenti sono errati termina con un errore
di utilizzo. `--output` e `--fetch` non sono ancora presenti.

### [output.rs](../sanitiser-cli/src/output.rs)

| Funzione | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `save_results` | `input: &Path`, `html: &[u8]`, `report: &SanitiseReport` | Crea e scrive i due output accanto all'input. Usa il report esistente e aggiunge al JSON il percorso di input e lo stato. | `anyhow::Result<(PathBuf, PathBuf)>`: percorso HTML e percorso JSON, oppure un errore. |

Per `cartella/pagina.html` produce:

- `cartella/pagina.cleaned.html`, con i byte HTML ricevuti;
- `cartella/pagina.json`, con `input`, `status` e `actions`.

Lo stato è `clean` se le azioni sono vuote, altrimenti `sanitized`.
`clean` riguarda soltanto le regole implementate: non certifica la sicurezza
del documento. Il JSON conserva i nomi dei campi di `SanitiseAction`.

I file sono creati con `File::create_new`: gli output esistenti non vengono
sovrascritti. In caso di errore la funzione tenta di eliminare soltanto gli
output creati dalla chiamata corrente. I risultati già salvati per file
precedenti del batch rimangono disponibili.

## Test presenti nei file

Le funzioni contrassegnate con `#[test]` non ricevono parametri: creano i propri
input e verificano il risultato con asserzioni. I test sotto `src/` sono
raccolti in moduli `tests`; quelli sotto `tests/` verificano le API pubbliche
o il programma eseguito come processo.

### Test in [src/policy/tests.rs](src/policy/tests.rs)

Queste funzioni restituiscono `()` e falliscono se un'asserzione non è soddisfatta.

| Funzione di test | Cosa verifica |
|---|---|
| `omitted_configuration_denies_all_scripts` | Le liste omesse o vuote non autorizzano script. |
| `loads_allow_lists_from_toml` | Il TOML viene caricato e le autorizzazioni rispettano normalizzazione e confronto esatto. |
| `rejects_invalid_configuration` | Sintassi, tipi e campi sconosciuti vengono rifiutati. |

### Test in [src/input/source.rs](src/input/source.rs)

Tutte restituiscono `io::Result<()>`: propagano gli errori I/O e usano
asserzioni per verificare il comportamento.

| Funzione di test | Cosa verifica |
|---|---|
| `recognizes_urls_comments_and_whitespace` | URL validi, commenti, righe vuote, CRLF e spazi Unicode. |
| `rejects_empty_mixed_and_non_utf8_lists` | I file vuoti, misti, non UTF-8 o con protocolli non supportati non sono liste URL. |
| `stops_reading_multiline_html_after_the_first_line` | Un HTML grande su più righe non viene letto integralmente per classificarlo. |

### Test in [src/parser/html.rs](src/parser/html.rs)

Queste funzioni restituiscono `()`.

| Funzione di test | Cosa verifica |
|---|---|
| `parses_html_with_implicit_closing_tags` | Il parser recupera tag di chiusura mancanti e costruisce il DOM. |
| `rejects_invalid_utf8` | La codifica UTF-8 non valida produce un errore. |
| `serializes_utf8_text_and_html_entities` | Testo Unicode ed entità vengono serializzati correttamente. |

### Test in [src/sanitizer/html.rs](src/sanitizer/html.rs)

Queste funzioni restituiscono `()`.

| Funzione di test | Cosa verifica |
|---|---|
| `removes_handlers_and_preserves_elements_text_and_other_attributes` | Rimozione degli eventi e conservazione degli altri contenuti. |
| `reports_attribute_and_distinguishes_repeated_elements` | Frammento dell'attributo e posizioni di elementi ripetuti. |
| `leaves_clean_document_unchanged` | Un documento già privo di eventi non viene modificato dalla regola. |
| `removes_handlers_from_svg_elements` | Rimozione degli eventi anche negli elementi SVG. |
| `removes_all_scripts_by_default_and_reports_original_positions` | La policy predefinita rimuove gli script e ne registra le posizioni. |
| `keeps_external_script_allowed_by_toml_policy` | Uno script esterno autorizzato rimane nel DOM. |
| `rejects_external_urls_that_only_resemble_an_allowed_url` | URL simili a quelli autorizzati non ottengono l'autorizzazione. |
| `rejects_unsupported_sources_even_when_explicitly_listed` | Riferimenti relativi, schemi non ammessi e URL con credenziali vengono rifiutati. |
| `authorizes_only_exact_inline_content` | L'allow-list inline richiede il contenuto esatto. |
| `removes_svg_and_template_scripts_with_complete_locations` | Rimozione degli script SVG e degli script nei template con percorsi completi. |
| `removes_event_handlers_even_from_an_authorized_script` | Un'autorizzazione dello script non conserva i suoi event handler. |
| `removes_reload_and_redirect_meta_tags_and_reports_original_positions` | Rimozione dei meta refresh di ricaricamento e redirect con relative azioni. |
| `recognizes_refresh_with_mixed_case_ascii_whitespace_and_html_entities` | Riconoscimento di refresh con differenze di caso, spazi o entità HTML. |
| `removes_refresh_even_with_missing_or_invalid_content` | Rimozione dei meta refresh anche senza un valore `content` valido. |
| `preserves_other_meta_tags_and_refresh_text_outside_meta_directives` | Conservazione degli altri meta e del testo che non è una direttiva refresh. |
| `removes_refresh_inside_template_and_reports_its_location` | Rimozione di refresh nei template e registrazione della posizione. |

### [sanitiser-core/tests/pipeline.rs](tests/pipeline.rs)

Le quattro funzioni non ricevono parametri e restituiscono `()`.

| Funzione di test | Cosa verifica |
|---|---|
| `sanitises_html_and_reports_each_applied_rule` | Il motore pubblico combina le tre regole e restituisce HTML e report coerenti. |
| `respects_script_policy_and_removes_handlers_on_allowed_scripts` | La pipeline rispetta la policy e rimuove gli eventi dagli script autorizzati. |
| `returns_empty_report_for_clean_html` | Le regole non producono azioni per un input pulito. |
| `returns_error_for_invalid_utf8` | L'API pubblica restituisce `SanitiseError::InvalidUtf8`. |

### [sanitiser-cli/tests/cli.rs](../sanitiser-cli/tests/cli.rs)

La struttura privata `TestFiles` contiene il percorso `root: PathBuf` di una
directory temporanea. Questi metodi preparano e puliscono i test:

| Metodo | Parametri ricevuti | Cosa fa | Restituisce |
|---|---|---|---|
| `TestFiles::new` | Nessuno | Crea una directory temporanea distinta per il test. | `io::Result<TestFiles>`. |
| `TestFiles::write` | `&self`, `name: &str`, `content: &[u8]` | Scrive un file di prova nella directory temporanea. | `io::Result<()>`. |
| `TestFiles::run` | `&self`, `args: &[&str]` | Avvia `web-sanitizer` nella directory del test e cattura l'esito del processo. | `io::Result<Output>`, con codice di uscita, stdout e stderr. |
| `TestFiles::drop` | `&mut self` | Alla fine del test tenta di rimuovere i file e la directory temporanea. | `()`; è il metodo del trait `Drop`. |

Le seguenti funzioni di test non ricevono parametri e restituiscono
`Result<(), Box<dyn Error>>`: `Ok(())` indica che il test è terminato;
gli errori possono essere propagati con `?` e le asserzioni controllano i risultati.

| Funzione di test | Cosa verifica |
|---|---|
| `applies_all_rules_and_saves_html_and_json` | HTML ripulito, JSON con tutte le azioni e conservazione dell'originale. |
| `accepts_clean_html_with_spaces_in_the_path` | Percorsi con spazi, testo Unicode e report `clean` con azioni vuote. |
| `processes_multiple_html_files_in_argument_order` | Batch sequenziale e salvataggio per estensioni HTML supportate. |
| `reports_missing_input_path` | Un percorso inesistente produce un errore. |
| `reports_invalid_utf8_from_the_engine_with_file_context` | L'errore UTF-8 contiene il nome del file e non produce output. |
| `rejects_non_html_files_including_binary_assets` | CSS e file binari non vengono trattati come HTML. |
| `processes_nested_html_and_skips_assets_and_outputs` | Verifica gli HTML nelle sottocartelle e l'esclusione degli altri asset e degli output precedenti. |
| `recognizes_urls_and_url_lists_without_downloading` | URL diretti e liste vengono riconosciuti senza avviare download. |
| `stops_processing_after_the_first_error` | Il batch si ferma al primo errore e conserva gli output precedenti. |
| `documents_supported_inputs_in_help_and_requires_an_input` | Guida del comando e obbligatorietà di almeno un input. |
| `preserves_existing_outputs_and_leaves_no_partial_pair` | Gli output esistenti sono preservati e una collisione non lascia un secondo file parziale. |
| `saves_beside_the_input_when_called_from_another_directory` | Gli output sono accanto all'input, anche cambiando directory di esecuzione. |

Dalla cartella `web_sanitiser/` si eseguono tutti i test con:

```powershell
cargo test --workspace --offline --locked
```
