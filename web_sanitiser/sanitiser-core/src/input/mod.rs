//! Il modulo di input raccoglie i documenti da sanitizzare.
//!
//! - [`source`] classifica gli argomenti e costruisce una lista di [`Input`].
//! - [`local`] legge i file e visita le directory.
//! - [`fetch_url`] scarica una pagina HTTP o HTTPS, controlla il tipo dichiarato
//!   e i primi byte e restituisce corpo e metadati in [`FetchResult`].
//!
//! Il parsing e le regole HTML restano nel percorso comune di [`crate::sanitise`].

pub mod local;
mod remote;
pub mod source;

pub use local::{read_file, single_file, walk_directory, AssetKind, LocalFile};
pub use remote::{fetch_url, FetchResult};
pub use source::{resolve_args, Input};
