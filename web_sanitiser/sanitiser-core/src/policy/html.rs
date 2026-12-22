/// Regole applicate agli elementi e agli attributi del DOM.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HtmlPolicy {
    pub remove_event_handlers: bool,
    pub remove_meta_refresh: bool,
    pub remove_iframes: bool,
    pub remove_objects: bool,
}

// Le regole omesse nel TOML restano attive anche se manca tutta la sezione [html].
impl Default for HtmlPolicy {
    fn default() -> Self {
        Self {
            remove_event_handlers: true,
            remove_meta_refresh: true,
            remove_iframes: true,
            remove_objects: true,
        }
    }
}
