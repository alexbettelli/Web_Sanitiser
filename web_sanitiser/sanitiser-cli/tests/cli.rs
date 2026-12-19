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
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn applies_config_to_files_and_directories() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("mia policy.toml", b"[scripts]\nallowed_inline = ['ok()']")?;
    fs::create_dir(files.root.join("pages"))?;
    for path in ["index.html", "pages/test.html"] {
        files.write(path, b"<script>ok()</script><script>other()</script>")?;
    }

    let result = files.run(&["--config", "mia policy.toml", "index.html", "pages"])?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for path in ["index.cleaned.html", "pages/test.cleaned.html"] {
        let html = fs::read_to_string(files.root.join(path))?;
        assert!(html.contains("<script>ok()</script>"));
        assert!(!html.contains("other()"));
    }
    Ok(())
}

#[test]
fn rejects_missing_or_invalid_config_before_writing_outputs() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("index.html", b"<p>Test</p>")?;
    files.write("invalid.toml", b"[scripts")?;
    files.write("unknown.toml", b"[scripts]\nunknown = true")?;
    for path in ["missing.toml", "invalid.toml", "unknown.toml"] {
        let result = files.run(&["--config", path, "index.html"])?;
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(path));
        assert!(!files.root.join("index.cleaned.html").exists());
        assert!(!files.root.join("index.json").exists());
    }
    Ok(())
}

#[test]
fn applies_all_rules_and_saves_html_and_json() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    let input = b"<meta http-equiv='refresh' content='0'><button onclick='evil()'>Premi</button><script>evil()</script>";
    files.write("pagina.html", input)?;

    let result = files.run(&["pagina.html"])?;
    let stdout = String::from_utf8_lossy(&result.stdout);

    assert!(result.status.success(), "{:?}", result);
    assert!(stdout.contains("[elaborato] pagina.html: azioni: 3;"));
    assert!(stdout.contains("HTML: pagina.cleaned.html; JSON: pagina.json"));
    assert!(result.stderr.is_empty());
    assert_eq!(fs::read(files.root.join("pagina.html"))?, input);

    let html = fs::read_to_string(files.root.join("pagina.cleaned.html"))?;
    assert!(html.contains("<button>Premi</button>"));
    assert!(!html.contains("onclick"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("http-equiv=\"refresh\""));

    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(files.root.join("pagina.json"))?)?;
    assert_eq!(report["input"], "pagina.html");
    assert_eq!(report["status"], "sanitized");
    let actions = report["actions"]
        .as_array()
        .expect("actions deve essere una lista");
    assert_eq!(actions.len(), 3);
    for rule in [
        "remove-event-handler",
        "remove-disallowed-script",
        "remove-meta-refresh",
    ] {
        let action = actions
            .iter()
            .find(|action| action["rule"] == rule)
            .expect("ogni rimozione deve essere riportata");
        assert!(action["location"]
            .as_str()
            .expect("location deve essere testo")
            .starts_with('/'));
        assert!(!action["original_fragment"]
            .as_str()
            .expect("frammento originale mancante")
            .is_empty());
        assert_eq!(action["replacement"], "");
    }
    assert_eq!(fs::read_dir(&files.root)?.count(), 3);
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
    let html = fs::read_to_string(files.root.join("pagina pulita.cleaned.html"))?;
    assert!(html.contains("<p>Città</p>"));
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(files.root.join("pagina pulita.json"))?)?;
    assert_eq!(report["status"], "clean");
    assert_eq!(report["actions"], serde_json::json!([]));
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
    for name in [
        "prima.cleaned.html",
        "prima.json",
        "seconda.cleaned.html",
        "seconda.json",
    ] {
        assert!(files.root.join(name).is_file(), "output mancante: {name}");
    }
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
    assert!(!files.root.join("invalida.cleaned.html").exists());
    assert!(!files.root.join("invalida.json").exists());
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
fn processes_nested_html_and_skips_assets_and_outputs() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    fs::create_dir(files.root.join("pages"))?;
    files.write("index.html", b"<p>Home</p>")?;
    files.write("pages/test.htm", b"<p onclick='test()'>Testo</p>")?;
    files.write("pages/info.xhtml", b"<p>Info</p>")?;
    files.write("pages/style.css", b"body {}")?;
    files.write("old.cleaned.html", b"<p>Old</p>")?;

    let result = files.run(&["."])?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for name in ["index", "pages/test", "pages/info"] {
        assert!(files.root.join(format!("{name}.cleaned.html")).exists());
        assert!(files.root.join(format!("{name}.json")).exists());
    }
    let html = fs::read_to_string(files.root.join("pages/test.cleaned.html"))?;
    assert!(html.contains("Testo") && !html.contains("onclick"));
    assert!(!files.root.join("pages/style.json").exists());
    assert!(!files.root.join("old.cleaned.cleaned.html").exists());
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
    assert!(files.root.join("prima.cleaned.html").is_file());
    assert!(files.root.join("prima.json").is_file());
    assert!(!files.root.join("invalida.cleaned.html").exists());
    assert!(!files.root.join("ultima.cleaned.html").exists());
    Ok(())
}

#[test]
fn documents_supported_inputs_in_help_and_requires_an_input() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;

    let help = files.run(&["--help"])?;
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("nome.cleaned.html e nome.json"));
    assert!(stdout.contains(".html, .htm, .xhtml"));

    let no_input = files.run(&[])?;
    assert!(!no_input.status.success());
    assert!(!no_input.stderr.is_empty());
    Ok(())
}

#[test]
fn preserves_existing_outputs_and_leaves_no_partial_pair() -> Result<(), Box<dyn Error>> {
    for existing in ["pagina.cleaned.html", "pagina.json"] {
        let files = TestFiles::new()?;
        let input = b"<p onclick='evil()'>Testo</p>";
        files.write("pagina.html", input)?;
        files.write(existing, b"da conservare")?;

        let result = files.run(&["pagina.html"])?;

        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(existing));
        assert_eq!(fs::read(files.root.join("pagina.html"))?, input);
        assert_eq!(fs::read(files.root.join(existing))?, b"da conservare");
        assert_eq!(fs::read_dir(&files.root)?.count(), 2);
    }
    Ok(())
}

#[test]
fn saves_beside_the_input_when_called_from_another_directory() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    let working_directory = TestFiles::new()?;
    files.write("pagina.html", b"<p>Testo</p>")?;
    let input = files.root.join("pagina.html");

    let result = working_directory.run(&[&input.to_string_lossy()])?;

    assert!(result.status.success(), "{:?}", result);
    assert!(files.root.join("pagina.cleaned.html").is_file());
    assert!(files.root.join("pagina.json").is_file());
    assert_eq!(fs::read_dir(&working_directory.root)?.count(), 0);
    Ok(())
}

#[test]
fn reports_removed_embedded_elements_with_original_positions() -> Result<(), Box<dyn Error>> {
    let files = TestFiles::new()?;
    files.write("index.html", b"<iframe src='a'></iframe><iframe src='b'></iframe><object><script>test()</script></object>")?;
    let result = files.run(&["index.html"])?;
    assert!(result.status.success());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(files.root.join("index.json"))?)?;
    let actions = report["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3);
    assert_eq!(actions[1]["rule"], "remove-iframe");
    assert_eq!(actions[1]["location"], "/html[1]/body[1]/iframe[2]");
    assert_eq!(actions[2]["rule"], "remove-object");
    assert_eq!(
        actions[2]["original_fragment"],
        "<object><script>test()</script></object>"
    );
    assert_eq!(actions[2]["replacement"], "");
    Ok(())
}
