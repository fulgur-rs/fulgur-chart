//! Loads the files that a Vega-Lite spec names in `data.url`.
//!
//! Only regular files below one directory are read: the spec's own, as for Jsonnet
//! imports, or `--data-root`. Nothing is ever fetched over a network. The library checks
//! the content (see `fulgur_chart::frontend::vegalite::data`).

use crate::jsonnet::read_bounded_file;
use fulgur_chart::frontend::vegalite::data::{
    DataLimits, DataRequest, DataResponse, LoadedData, data_requests, resolve_data,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use url::Url;

/// Longest part of a URL shown in an error.
const MAX_SHOWN_URL_CHARS: usize = 200;

/// Replace every `data.url` in a Vega-Lite spec with the rows of the file it names. `None`
/// when the spec has no `data.url`.
///
/// `spec_path` is the input argument (`-` for stdin). Errors name the place in the spec.
pub fn load_url_data(
    spec: Value,
    spec_path: &str,
    data_root: Option<&str>,
) -> Result<Option<Value>, String> {
    let limits = DataLimits::default();
    let requests = data_requests(&spec, &limits).map_err(|error| error.to_string())?;
    let Some(first) = requests.first() else {
        return Ok(None);
    };
    let directory = match data_root {
        Some(root) => DataDirectory::open(Path::new(root))
            .map_err(|error| format!("failed to open data root '{root}': {error}"))?,
        None if spec_path == "-" => {
            return Err(format!(
                "{}: a spec from stdin has no directory to load data from; pass --data-root <DIR>",
                first.path
            ));
        }
        None => DataDirectory::open(parent_directory(Path::new(spec_path)))
            .map_err(|error| format!("failed to open the directory of '{spec_path}': {error}"))?,
    };
    let loaded = directory.load(&requests, &limits)?;
    resolve_data(spec, loaded, &limits)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// The directory that relative URLs start from and that no file may be outside of.
struct DataDirectory {
    root: PathBuf,
    url: Url,
}

impl DataDirectory {
    fn open(path: &Path) -> std::io::Result<Self> {
        let root = path.canonicalize()?;
        if !root.is_dir() {
            return Err(std::io::ErrorKind::NotADirectory.into());
        }
        let url = directory_url(&root)
            .ok_or_else(|| std::io::Error::other("the path has no file URL"))?;
        Ok(Self { root, url })
    }

    fn load(&self, requests: &[DataRequest], limits: &DataLimits) -> Result<LoadedData, String> {
        let mut loaded = LoadedData::new();
        let mut total_bytes = 0;
        for request in requests {
            let bytes = self
                .read(&request.url, limits, total_bytes)
                .map_err(|reason| {
                    format!("{}: {}: {reason}", request.path, shown_url(&request.url))
                })?;
            total_bytes += bytes.len();
            let response = DataResponse {
                bytes,
                content_type: None,
            };
            loaded.insert(request.url.clone(), response);
        }
        Ok(loaded)
    }

    /// Read the file at `url`. `used_bytes` counts toward the limit on all files.
    fn read(&self, url: &str, limits: &DataLimits, used_bytes: usize) -> Result<Vec<u8>, String> {
        let path = self.resolve(url)?;
        let remaining = limits.max_total_bytes - used_bytes;
        let read = read_bounded_file(&path, limits.max_response_bytes.min(remaining))
            .map_err(|error| format!("failed to read the file: {error}"))?;
        if !read.too_large {
            return Ok(read.bytes);
        }
        let (limit, max) = if read.observed_len > limits.max_response_bytes as u64 {
            ("max_response_bytes", limits.max_response_bytes)
        } else {
            ("max_total_bytes", limits.max_total_bytes)
        };
        Err(format!("the file exceeds {limit} ({max})"))
    }

    /// The real path of the file at `url`, once symlinks and `..` are followed.
    fn resolve(&self, url: &str) -> Result<PathBuf, String> {
        let url = self
            .url
            .join(url)
            .map_err(|error| format!("invalid URL: {error}"))?;
        // A host names another machine (a UNC share on Windows).
        let is_local = matches!(url.host_str(), None | Some("" | "localhost"));
        if url.scheme() != "file" || !is_local {
            return Err("only local files can be loaded".into());
        }
        let path = file_path(&url).ok_or_else(|| "the URL is not a file path".to_string())?;
        let path = path
            .canonicalize()
            .map_err(|error| format!("failed to find the file: {error}"))?;
        if !path.starts_with(&self.root) {
            return Err(format!("the file is outside '{}'", self.root.display()));
        }
        Ok(path)
    }
}

#[cfg(any(unix, windows))]
fn directory_url(path: &Path) -> Option<Url> {
    Url::from_directory_path(path).ok()
}

#[cfg(any(unix, windows))]
fn file_path(url: &Url) -> Option<PathBuf> {
    url.to_file_path().ok()
}

// The `url` crate converts paths only where there are files. CI still checks that the CLI
// compiles for wasm32-unknown-unknown.
#[cfg(not(any(unix, windows)))]
fn directory_url(_path: &Path) -> Option<Url> {
    None
}

#[cfg(not(any(unix, windows)))]
fn file_path(_url: &Url) -> Option<PathBuf> {
    None
}

/// `url` as a quoted, escaped and shortened string.
fn shown_url(url: &str) -> String {
    match url.char_indices().nth(MAX_SHOWN_URL_CHARS) {
        Some((end, _)) => format!("{:?}...", &url[..end]),
        None => format!("{url:?}"),
    }
}
