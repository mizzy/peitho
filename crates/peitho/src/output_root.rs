use std::{
    env, fs, io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use miette::IntoDiagnostic;

/// An output directory proven disjoint from the build's sources before any writes.
pub(super) struct OutputRoot {
    directory: PathBuf,
    input_paths: Arc<[PathBuf]>,
}

impl OutputRoot {
    pub(super) fn new(directory: &Path, input_paths: &[PathBuf]) -> miette::Result<Self> {
        let output_forms = path_forms(directory).into_diagnostic()?;
        for input in input_paths {
            let input_forms = path_forms(input).into_diagnostic()?;
            let is_directory = input.is_dir();
            let overlaps = output_forms.iter().any(|output| {
                input_forms.iter().any(|source| {
                    source.starts_with(output) || (is_directory && output.starts_with(source))
                })
            });
            if overlaps {
                return Err(miette::miette!(
                    help =
                        "choose an output directory outside the deck's sources, e.g. the default",
                    "output directory {} overlaps build input {}",
                    directory.display(),
                    input.display()
                ));
            }
        }
        Ok(Self {
            directory: directory.to_path_buf(),
            input_paths: input_paths.into(),
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.directory
    }

    pub(super) fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.directory.join(path)
    }

    pub(super) fn child(&self, name: impl AsRef<Path>) -> miette::Result<Self> {
        Self::new(&self.join(name), &self.input_paths)
    }

    pub(super) fn write_file(&self, name: &str, contents: impl AsRef<[u8]>) -> io::Result<()> {
        fs::write(self.join(name), contents)
    }

    /// Remove a generated directory if it exists; callers create it only when needed.
    pub(super) fn clear_dir(&self, name: &str) -> miette::Result<()> {
        let path = self.join(name);
        if path.exists() {
            fs::remove_dir_all(path).into_diagnostic()?;
        }
        Ok(())
    }

    pub(super) fn remove_file(&self, name: &str) -> miette::Result<()> {
        match fs::remove_file(self.join(name)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).into_diagnostic(),
        }
    }
}

/// Keep lexical and canonical identities, including symlink locations after a
/// parent alias resolves (e.g. macOS's /var -> /private/var).
fn path_forms(path: &Path) -> io::Result<Vec<PathBuf>> {
    let absolute = absolute_path(path)?;
    let mut forms = vec![
        normalize_absolute(&absolute),
        canonicalize_with_missing(&absolute)?,
    ];
    for prefix in absolute.ancestors().skip(1) {
        match fs::symlink_metadata(prefix) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let suffix = absolute.strip_prefix(prefix).expect("ancestor is a prefix");
                forms.push(normalize_absolute(&fs::canonicalize(prefix)?.join(suffix)));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    forms.sort();
    forms.dedup();
    Ok(forms)
}

fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(env::current_dir()?.join(path))
    }
}

/// Lexical identity must retain symlink locations, independently of filesystem identity.
fn normalize_absolute(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

/// Resolve existing symlinks even when the output's final directories do not exist yet.
fn canonicalize_with_missing(path: &Path) -> io::Result<PathBuf> {
    let mut ancestor = path;
    let mut missing = Vec::new();
    let mut missing_parent = false;
    loop {
        match fs::canonicalize(ancestor) {
            Ok(mut canonical) => {
                for component in missing.into_iter().rev() {
                    canonical.push(component);
                }
                let normalized = normalize_absolute(&canonical);
                // Removing a missing `a/..` can expose another existing symlink.
                return if missing_parent {
                    canonicalize_with_missing(&normalized)
                } else {
                    Ok(normalized)
                };
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let component = ancestor.components().next_back().ok_or(err)?;
                missing_parent |= component == Component::ParentDir;
                missing.push(component.as_os_str().to_os_string());
                ancestor = ancestor.parent().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "no existing output ancestor")
                })?;
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_inside_directory_input_is_refused_before_creation() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        fs::write(&deck, "# Source\n").unwrap();
        let fonts = dir.path().join("fonts");
        fs::create_dir(&fonts).unwrap();
        fs::write(fonts.join("source.woff2"), b"font").unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        let out = fonts.join("out");
        let err = OutputRoot::new(&out, &artifacts.input_paths)
            .err()
            .expect("directory input must not contain output");
        assert!(err.to_string().contains("fonts"));
        assert_eq!(
            err.help().unwrap().to_string(),
            "choose an output directory outside the deck's sources, e.g. the default"
        );
        assert!(!out.exists());
    }

    #[cfg(unix)]
    #[test]
    fn canonical_output_inside_symlinked_directory_input_is_refused() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        fs::write(&deck, "# Source\n").unwrap();
        let fonts = dir.path().join("fonts");
        fs::create_dir(&fonts).unwrap();
        fs::write(fonts.join("source.woff2"), b"font").unwrap();
        symlink("fonts", dir.path().join("alias")).unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        let out = dir.path().join("alias/fresh/out");
        let err = OutputRoot::new(&out, &artifacts.input_paths)
            .err()
            .expect("canonical overlap must be refused");
        assert!(err.to_string().contains("fonts"));
        assert!(!fonts.join("fresh").exists());
    }

    #[cfg(unix)]
    #[test]
    fn missing_parent_segments_do_not_hide_canonical_directory_overlap() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        fs::write(&deck, "# Source\n").unwrap();
        fs::create_dir(dir.path().join("fonts")).unwrap();
        symlink("fonts", dir.path().join("alias")).unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        let out = dir.path().join("missing/../alias/fresh/out");
        assert!(OutputRoot::new(&out, &artifacts.input_paths).is_err());
        assert!(!dir.path().join("missing").exists());
        assert!(!dir.path().join("fonts/fresh").exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_output_is_compared_with_lexical_input_location() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        fs::write(dir.path().join("original.gif"), b"GIF89a").unwrap();
        let input = out.join("linked.gif");
        symlink("../original.gif", &input).unwrap();
        let alias = dir.path().join("alias");
        symlink("out", &alias).unwrap();
        assert!(OutputRoot::new(&alias, &[input]).is_err());
        assert_eq!(
            fs::read(dir.path().join("original.gif")).unwrap(),
            b"GIF89a"
        );
    }

    #[cfg(unix)]
    #[test]
    fn canonical_output_contains_symlinked_deck_is_refused() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("source.md"), "# Source\n").unwrap();
        let deck = dir.path().join("deck.md");
        symlink("out/source.md", &deck).unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        assert!(OutputRoot::new(&out, &artifacts.input_paths).is_err());
        assert_eq!(
            fs::read_to_string(out.join("source.md")).unwrap(),
            "# Source\n"
        );
    }
}
