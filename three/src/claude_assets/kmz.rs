//! KMZ (zipped KML + COLLADA) loader.
//!
//! Reference: Three.js r188 (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391),
//! blob path `examples/jsm/loaders/KMZLoader.js`. Source-level translation of
//! `KMZLoader.parse`.
//!
//! Ported:
//! - `unzipSync` via [`crate::claude_assets::archive::unzip`].
//! - `doc.kml` present: decoded as text, parsed as XML, the first
//!   `Placemark Model Link href` element (descendant combinators, local
//!   names) gives the model path; the zip entry with exactly that name is
//!   decoded and handed to [`ColladaLoader::parse`] with an empty texture
//!   base (the JS calls `parse( text )` without a path). A missing entry
//!   decodes to `""`, which yields the empty-scene result as in JS.
//! - `doc.kml` missing: the first entry whose last `.`-separated extension,
//!   lower-cased, is `dae`.
//! - Nothing found: `{ scene: new Group() }`, here `collada: None`.
//! - The `LoadingManager` URL modifier (`findFile`: the first entry whose
//!   name ends with the requested URL) is [`KmzResult::find_file`]; all zip
//!   entries are kept in [`KmzResult::resources`] for texture lookups
//!   (textures in the COLLADA result keep their unresolved `url`).
//!
//! Not ported: `load()`/`FileLoader`, Blob/object URLs, texture loading.
//!
//! Known deviations from JS:
//! - Entries are enumerated in name order (the archive helper returns a
//!   sorted map) instead of fflate's archive order, for the `.dae` fallback
//!   and `findFile`.
//! - A `doc.kml` that is not well-formed XML finds no model (as the JS
//!   `parsererror` document does) and falls through to the empty result.
//! - COLLADA errors propagate as [`KmzError::Collada`] (including XML errors,
//!   where the JS `ColladaLoader.parse` returns `null`).
use std::fmt;

use crate::claude_assets::archive::{self, ArchiveError, ZipEntries, MAX_INFLATED};
use crate::claude_assets::collada::{ColladaError, ColladaLoader, ColladaResult};
use crate::claude_assets::xml::{self, local_name, XmlElement};

/// Errors of [`KMZLoader::parse`].
#[derive(Clone, Debug, PartialEq)]
pub enum KmzError {
    /// The zip could not be read (fflate throws).
    Archive(ArchiveError),
    /// The embedded COLLADA document failed to load.
    Collada(ColladaError),
}
impl fmt::Display for KmzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Archive(e) => write!(f, "kmz: archive error: {e:?}"),
            Self::Collada(e) => write!(f, "kmz: {e}"),
        }
    }
}
impl std::error::Error for KmzError {}
impl From<ArchiveError> for KmzError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}
impl From<ColladaError> for KmzError {
    fn from(e: ColladaError) -> Self {
        Self::Collada(e)
    }
}

/// Result of [`KMZLoader::parse`].
#[derive(Clone, Debug, PartialEq)]
pub struct KmzResult {
    /// The `ColladaLoader.parse` result; `None` for `{ scene: new Group() }`.
    pub collada: Option<ColladaResult>,
    /// The zip entry name handed to the COLLADA loader.
    pub model_path: Option<String>,
    /// All zip entries (the `zip` object).
    pub resources: ZipEntries,
}
impl KmzResult {
    /// `findFile( url )`: the first entry whose name ends with `url`.
    pub fn find_file(&self, url: &str) -> Option<&[u8]> {
        self.resources
            .iter()
            .find(|(path, _)| path.ends_with(url))
            .map(|(_, data)| data.as_slice())
    }
}

/// r188 `KMZLoader` (parse only).
#[derive(Clone, Debug, Default)]
pub struct KMZLoader;
impl KMZLoader {
    pub fn new() -> Self {
        Self
    }

    /// `parse( data )`.
    pub fn parse(&self, data: &[u8]) -> Result<KmzResult, KmzError> {
        let zip = archive::unzip(data, MAX_INFLATED)?;
        let mut model_path = None;
        let mut found = false;
        if let Some(kml) = zip.get("doc.kml") {
            if let Ok(doc) = xml::parse(&archive::decode_text(kml)) {
                if let Some(href) = query_placemark_model_link_href(&doc) {
                    model_path = Some(href.text());
                    found = true;
                }
            }
        } else {
            // console.warn( 'KMZLoader: Missing doc.kml file.' )
            for path in zip.keys() {
                let extension = path.rsplit('.').next().unwrap_or("").to_lowercase();
                if extension == "dae" {
                    model_path = Some(path.clone());
                    found = true;
                    break;
                }
            }
        }
        if !found {
            // console.error( 'KMZLoader: Couldn\'t find .dae file.' )
            return Ok(KmzResult {
                collada: None,
                model_path: None,
                resources: zip,
            });
        }
        // `new TextDecoder().decode( zip[ path ] )`; `undefined` decodes to "".
        let text = model_path
            .as_ref()
            .and_then(|p| zip.get(p))
            .map(|b| archive::decode_text(b))
            .unwrap_or_default();
        let collada = ColladaLoader::new().parse(&text, "")?;
        Ok(KmzResult {
            collada: Some(collada),
            model_path,
            resources: zip,
        })
    }
}

/// `xml.querySelector( 'Placemark Model Link href' )`: the first element in
/// document order named `href` with ancestors `Link`, `Model`, `Placemark`
/// (in that nesting order, not necessarily direct). The document element
/// itself can match a compound.
fn query_placemark_model_link_href(root: &XmlElement) -> Option<&XmlElement> {
    const CHAIN: [&str; 3] = ["Placemark", "Model", "Link"];
    fn matches(ancestors: &[&XmlElement]) -> bool {
        // Match the chain right to left against the ancestors, innermost first.
        let mut want = CHAIN.len();
        for a in ancestors.iter().rev() {
            if want == 0 {
                break;
            }
            if local_name(&a.name) == CHAIN[want - 1] {
                want -= 1;
            }
        }
        want == 0
    }
    // Iterative pre-order walk with the ancestor path.
    let mut path: Vec<&XmlElement> = Vec::new();
    let mut stack: Vec<(usize, &XmlElement)> = vec![(0, root)];
    while let Some((depth, e)) = stack.pop() {
        path.truncate(depth);
        if local_name(&e.name) == "href" && matches(&path) {
            return Some(e);
        }
        path.push(e);
        let n = stack.len();
        stack.extend(e.elements().map(|c| (depth + 1, c)));
        stack[n..].reverse();
    }
    None
}
