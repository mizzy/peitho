use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use miette::IntoDiagnostic;

use super::BuildArtifacts;

/// An output directory whose cleanup always preserves the build's source inputs.
pub(super) struct OutputRoot {
    directory: PathBuf,
    canonical_inputs: Arc<[PathBuf]>,
}

impl OutputRoot {
    pub(super) fn new(directory: &Path, artifacts: &BuildArtifacts) -> miette::Result<Self> {
        let mut inputs = artifacts
            .input_paths
            .iter()
            .map(fs::canonicalize)
            .collect::<io::Result<Vec<_>>>()
            .into_diagnostic()?;
        inputs.sort();
        inputs.dedup();
        Ok(Self {
            directory: directory.to_path_buf(),
            canonical_inputs: inputs.into(),
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.directory
    }

    pub(super) fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.directory.join(path)
    }

    pub(super) fn child(&self, name: impl AsRef<Path>) -> Self {
        Self {
            directory: self.join(name),
            canonical_inputs: Arc::clone(&self.canonical_inputs),
        }
    }

    /// Remove a generated directory if it exists; callers create it only when needed.
    pub(super) fn clear_dir(&self, name: &str) -> miette::Result<()> {
        let path = self.join(name);
        if path.exists() {
            self.ensure_removal_safe(&path)?;
            fs::remove_dir_all(path).into_diagnostic()?;
        }
        Ok(())
    }

    pub(super) fn remove_file(&self, name: &str) -> miette::Result<()> {
        let path = self.join(name);
        self.ensure_removal_safe(&path)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).into_diagnostic(),
        }
    }

    fn ensure_removal_safe(&self, path: &Path) -> miette::Result<()> {
        let removal = match fs::canonicalize(path) {
            Ok(path) => path,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err).into_diagnostic(),
        };
        for input in self.canonical_inputs.iter() {
            if input.starts_with(&removal) {
                return Err(miette::miette!(
                    help = "choose a different output directory with --out",
                    "refusing to remove {}: it contains build input {}",
                    removal.display(),
                    input.display()
                ));
            }
        }
        Ok(())
    }
}
