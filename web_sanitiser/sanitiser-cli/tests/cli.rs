use std::error::Error;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct TestFiles {
    root: PathBuf,
}

impl TestFiles {
    fn new() -> io::Result<Self> {
        loop {
            let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("web-sanitiser-cli-{}-{id}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => return Ok(Self { root }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    fn write(&self, name: &str, content: &[u8]) -> io::Result<()> {
        fs::write(self.root.join(name), content)
    }

    fn run(&self, args: &[&str]) -> io::Result<Output> {
        Command::new(env!("CARGO_BIN_EXE_web-sanitizer"))
            .current_dir(&self.root)
            .args(args)
            .output()
    }
}

impl Drop for TestFiles {
    fn drop(&mut self) {
        // Le fixture sono solo file direttamente dentro questa directory.
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&self.root);
    }
}

#[test]
fn applies_all_rules_without_writing_output_files() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    let input = b"<meta http-equiv='refresh' content='0'><button onclick='evil()'>Premi</button><script>evil()</script>";
    files.write("pagina.html", input)?;

    let result = files.run(&["pagina.html"])?;
    let stdout = String::from_utf8_lossy(&result.stdout);

    assert!(result.status.success(), "{:?}", result);
    assert!(stdout.contains("[elaborato] pagina.html: azioni: 3;"));
    assert!(stdout.contains("in memoria, nessun file salvato"));
    assert!(result.stderr.is_empty());
    assert_eq!(fs::read(files.root.join("pagina.html"))?, input);
    assert_eq!(fs::read_dir(&files.root)?.count(), 1);
    Ok(())
}

#[test]
fn accepts_clean_html_with_spaces_in_the_path() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("pagina pulita.html", "<p>Città</p>".as_bytes())?;

    let result = files.run(&["pagina pulita.html"])?;

    assert!(result.status.success(), "{:?}", result);
    assert!(String::from_utf8_lossy(&result.stdout)
        .contains("[elaborato] pagina pulita.html: azioni: 0;"));
    Ok(())
}

#[test]
fn processes_multiple_html_files_in_argument_order() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("prima.HTM", b"<script>evil()</script>")?;
    files.write("seconda.xhtml", b"<p>Testo</p>")?;

    let result = files.run(&["prima.HTM", "seconda.xhtml"])?;
    let stdout = String::from_utf8(result.stdout)?;
    let lines: Vec<_> = stdout.lines().collect();

    assert!(result.status.success());
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("prima.HTM: azioni: 1;"));
    assert!(lines[1].contains("seconda.xhtml: azioni: 0;"));
    Ok(())
}

#[test]
fn reports_missing_input_path() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;

    let result = files.run(&["assente.html"])?;
    let stderr = String::from_utf8_lossy(&result.stderr);

    assert!(!result.status.success());
    assert!(stderr.contains("il percorso non esiste: assente.html"));
    assert!(result.stdout.is_empty());
    Ok(())
}

#[test]
fn reports_invalid_utf8_from_the_engine_with_file_context() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("invalida.html", b"<p>\xff</p>")?;

    let result = files.run(&["invalida.html"])?;
    let stderr = String::from_utf8_lossy(&result.stderr);

    assert!(!result.status.success());
    assert!(stderr.contains("impossibile elaborare il file invalida.html"));
    assert!(stderr.contains("il contenuto HTML non è UTF-8 valido"));
    assert!(result.stdout.is_empty());
    Ok(())
}

#[test]
fn rejects_non_html_files_including_binary_assets() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("style.css", b"body { color: red; }")?;
    files.write("image.png", b"\x89PNG\r\n\x1a\n")?;

    for name in ["style.css", "image.png"] {
        let result = files.run(&[name])?;
        let stderr = String::from_utf8_lossy(&result.stderr);

        assert!(!result.status.success());
        assert!(stderr.contains(&format!("tipo di file non supportato: {name}")));
        assert!(result.stdout.is_empty());
    }
    Ok(())
}

#[test]
fn preserves_directory_listing_and_reports_unsupported_processing() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("pagina.html", b"<p>Testo</p>")?;

    let result = files.run(&["."])?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);

    assert!(!result.status.success());
    assert!(stdout.contains("[directory] ."));
    assert!(stdout.contains("pagina.html (Html)"));
    assert!(!stdout.contains("[elaborato]"));
    assert!(stderr.contains("directory riconosciuta ma elaborazione non ancora supportata"));
    Ok(())
}

#[test]
fn recognizes_urls_and_url_lists_without_downloading() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("urls.txt", b"# Elenco\n\nhttps://example.invalid/page\n")?;

    for args in [["https://example.invalid/page"], ["urls.txt"]] {
        let result = files.run(&args)?;
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);

        assert!(!result.status.success());
        assert!(stdout.contains("[url]       https://example.invalid/page"));
        assert!(!stdout.contains("[elaborato]"));
        assert!(stderr.contains("download ed elaborazione non ancora supportati"));
    }
    Ok(())
}

#[test]
fn stops_processing_after_the_first_error() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("prima.html", b"<script>evil()</script>")?;
    files.write("invalida.html", b"\xff")?;
    files.write("ultima.html", b"<p>Testo</p>")?;

    let result = files.run(&["prima.html", "invalida.html", "ultima.html"])?;
    let stdout = String::from_utf8_lossy(&result.stdout);

    assert!(!result.status.success());
    assert!(stdout.contains("[elaborato] prima.html: azioni: 1;"));
    assert!(!stdout.contains("ultima.html"));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalida.html"));
    Ok(())
}

#[test]
fn documents_supported_inputs_in_help_and_requires_an_input() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;

    let help = files.run(&["--help"])?;
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("non salva file"));
    assert!(stdout.contains(".html, .htm, .xhtml"));

    let no_input = files.run(&[])?;
    assert!(!no_input.status.success());
    assert!(!no_input.stderr.is_empty());
    Ok(())
}
