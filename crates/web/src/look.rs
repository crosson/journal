//! The operator's own look: a style sheet, and HTML above and below each
//! page (SPEC §3). They are the operator's words, so they are shown as
//! they are, but the strict CSP still holds: no scripts, nothing from
//! other sites.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Bigger than this is surely the wrong file.
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub css: String,
    pub header: String,
    pub footer: String,
}

/// Where each part is, if set. Ads are in `ads`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LookFiles {
    pub css: Option<PathBuf>,
    pub header: Option<PathBuf>,
    pub footer: Option<PathBuf>,
    pub ad_top: Option<PathBuf>,
    pub ad_side: Option<PathBuf>,
    pub ad_bottom: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LookError {
    NoFile(PathBuf),
    TooBig(PathBuf),
    NotText(PathBuf),
}

impl fmt::Display for LookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LookError::NoFile(path) => write!(f, "could not read {}", path.display()),
            LookError::TooBig(path) => {
                write!(f, "{} is over {} KB", path.display(), MAX_BYTES / 1024)
            }
            LookError::NotText(path) => write!(f, "{} is not plain text", path.display()),
        }
    }
}

impl std::error::Error for LookError {}

impl Look {
    pub fn load(files: &LookFiles) -> Result<Look, LookError> {
        Ok(Look {
            css: read(files.css.as_deref())?,
            header: read(files.header.as_deref())?,
            footer: read(files.footer.as_deref())?,
        })
    }
}

pub fn read(path: Option<&Path>) -> Result<String, LookError> {
    let Some(path) = path else {
        return Ok(String::new());
    };
    let no_file = |_| LookError::NoFile(path.to_path_buf());
    let file = File::open(path).map_err(no_file)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(no_file)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(LookError::TooBig(path.to_path_buf()));
    }
    String::from_utf8(bytes).map_err(|_| LookError::NotText(path.to_path_buf()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn with(css: &Path) -> LookFiles {
        LookFiles {
            css: Some(css.to_path_buf()),
            ..LookFiles::default()
        }
    }

    #[test]
    fn nothing_set_is_no_look() {
        assert_eq!(Look::load(&LookFiles::default()), Ok(Look::default()));
    }

    #[test]
    fn reads_text_and_refuses_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("site.css");
        assert_eq!(
            Look::load(&with(&path)),
            Err(LookError::NoFile(path.clone()))
        );
        std::fs::write(&path, "body {}").unwrap();
        assert_eq!(Look::load(&with(&path)).unwrap().css, "body {}");
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(
            Look::load(&with(&path)),
            Err(LookError::NotText(path.clone()))
        );
        std::fs::write(&path, vec![b'a'; 256 * 1024 + 1]).unwrap();
        assert_eq!(Look::load(&with(&path)), Err(LookError::TooBig(path)));
    }
}
