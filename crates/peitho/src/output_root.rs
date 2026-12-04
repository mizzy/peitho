use std::{
    env, fs, io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use miette::IntoDiagnostic;

/// Source directories differ by how the build reads them. Only fonts recurse.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum BuildInput {
    File(PathBuf),
    Directory(PathBuf),
    RecursiveDirectory(PathBuf),
}

impl BuildInput {
    fn path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Directory(path) | Self::RecursiveDirectory(path) => path,
        }
    }

    fn is_recursive(&self) -> bool {
        matches!(self, Self::RecursiveDirectory(_))
    }
}

/// An output directory checked against build inputs before any writes.
pub(super) struct OutputRoot {
    directory: PathBuf,
    input_paths: Arc<[BuildInput]>,
}

impl OutputRoot {
    pub(super) fn new(directory: &Path, input_paths: &[BuildInput]) -> miette::Result<Self> {
        ensure_output_disjoint(directory, input_paths, OutputKind::Directory)?;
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

    fn child(&self, name: impl AsRef<Path>) -> miette::Result<Self> {
        Self::new(&self.join(name), &self.input_paths)
    }

    pub(super) fn write_file(&self, name: &str, contents: impl AsRef<[u8]>) -> io::Result<()> {
        fs::write(self.join(name), contents)
    }

    /// Remove a generated directory if it exists; callers create it only when needed.
    pub(super) fn clear_dir(&self, name: impl AsRef<Path>) -> miette::Result<()> {
        let name = name.as_ref();
        validate_cleanup_name(name)?;
        let path = self.join(name);
        if path.exists() {
            fs::remove_dir_all(path).into_diagnostic()?;
        }
        Ok(())
    }

    pub(super) fn remove_file(&self, name: &str) -> miette::Result<()> {
        let name = Path::new(name);
        validate_cleanup_name(name)?;
        match fs::remove_file(self.join(name)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).into_diagnostic(),
        }
    }
}

fn validate_cleanup_name(name: &Path) -> miette::Result<()> {
    let mut components = name.components();
    let single_normal = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(component)), None) if component == name.as_os_str()
    );
    let bytes = name.as_os_str().as_encoded_bytes();
    if !single_normal || bytes.contains(&b'/') || bytes.contains(&b'\\') {
        return Err(miette::miette!(
            "output cleanup name must be a single normal file-name component: {}",
            name.display()
        ));
    }
    Ok(())
}

// Peitho owns whole cache roots and may replace them. Author-chosen output
// roots may contain unrelated user files, so OutputRoot cannot reset itself.
pub(super) struct CacheRoot {
    output: OutputRoot,
}

impl CacheRoot {
    pub(super) fn present(input_paths: &[BuildInput]) -> miette::Result<Self> {
        Ok(Self {
            output: OutputRoot::new(Path::new(super::PRESENT_CACHE), input_paths)?,
        })
    }

    pub(super) fn preview_generation(cache: &OutputRoot, generation: u64) -> miette::Result<Self> {
        if !cache.path().ends_with(super::PREVIEW_CACHE) {
            return Err(miette::miette!(
                "preview generations must be inside the peitho-private {} cache",
                super::PREVIEW_CACHE
            ));
        }
        Ok(Self {
            output: cache.child(super::preview_generation_name(generation))?,
        })
    }

    pub(super) fn as_output(&self) -> &OutputRoot {
        &self.output
    }

    pub(super) fn reset(&self) -> miette::Result<()> {
        match fs::remove_dir_all(self.output.path()) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).into_diagnostic(),
        }
        fs::create_dir_all(self.output.path()).into_diagnostic()
    }
}

/// A final PDF or PPTX destination checked before emitting its workspace or starting Chrome.
pub(super) struct OutputFile {
    file: PathBuf,
}

impl OutputFile {
    pub(super) fn new(file: &Path, input_paths: &[BuildInput]) -> miette::Result<Self> {
        ensure_output_disjoint(file, input_paths, OutputKind::File)?;
        Ok(Self {
            file: file.to_path_buf(),
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.file
    }

    pub(super) fn write(&self, contents: impl AsRef<[u8]>) -> io::Result<()> {
        fs::write(&self.file, contents)
    }
}

#[derive(Clone, Copy)]
enum OutputKind {
    Directory,
    File,
}

impl OutputKind {
    fn name(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
        }
    }
}

fn ensure_output_disjoint(
    path: &Path,
    input_paths: &[BuildInput],
    kind: OutputKind,
) -> miette::Result<()> {
    let output_forms = path_forms(path).into_diagnostic()?;
    for input in input_paths {
        let input_forms = path_forms(input.path()).into_diagnostic()?;
        let overlaps = output_forms.iter().any(|output| {
            input_forms.iter().any(|source| {
                let contains_input = match kind {
                    OutputKind::Directory => source.starts_with(output),
                    OutputKind::File => source == output,
                };
                contains_input || (input.is_recursive() && output.starts_with(source))
            })
        });
        if overlaps {
            return Err(miette::miette!(
                help = format!(
                    "choose an output {} outside the deck's sources, e.g. the default",
                    kind.name()
                ),
                "output {} {} overlaps build input {}",
                kind.name(),
                path.display(),
                input.path().display()
            ));
        }
    }
    Ok(())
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
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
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
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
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

    fn assert_invalid_cleanup_names_are_refused(clear_directory: bool) {
        for invalid in [
            "../sibling",
            "..",
            ".",
            "",
            "nested/child",
            "nested/",
            "nested/.",
            "./nested",
            "nested//child",
            r"nested\child",
            "absolute",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root_path = dir.path().join("output");
            fs::create_dir_all(root_path.join("nested/child")).unwrap();
            fs::write(root_path.join("nested/child/file.bin"), b"keep child").unwrap();
            fs::write(dir.path().join("source.md"), b"keep source").unwrap();
            let sibling = dir.path().join("sibling");
            if clear_directory {
                fs::create_dir(&sibling).unwrap();
                fs::write(sibling.join("file.bin"), b"keep sibling").unwrap();
            } else {
                fs::write(&sibling, b"keep sibling").unwrap();
            }
            let root = OutputRoot::new(&root_path, &[]).unwrap();
            let name = if invalid == "absolute" {
                sibling.to_str().unwrap()
            } else {
                invalid
            };
            let result = if clear_directory {
                root.clear_dir(name)
            } else {
                root.remove_file(name)
            };
            let err = result.expect_err("cleanup must refuse a non-filename path");
            assert!(
                err.to_string()
                    .contains("single normal file-name component"),
                "{name}: {err}"
            );
            assert_eq!(
                fs::read(dir.path().join("source.md")).unwrap(),
                b"keep source"
            );
            assert_eq!(
                fs::read(root_path.join("nested/child/file.bin")).unwrap(),
                b"keep child"
            );
            let sibling_file = if clear_directory {
                sibling.join("file.bin")
            } else {
                sibling
            };
            assert_eq!(fs::read(sibling_file).unwrap(), b"keep sibling");
        }
    }

    #[test]
    fn clear_dir_rejects_non_filename_paths_without_mutation() {
        assert_invalid_cleanup_names_are_refused(true);
    }

    #[test]
    fn remove_file_rejects_non_filename_paths_without_mutation() {
        assert_invalid_cleanup_names_are_refused(false);
    }

    #[test]
    fn cache_reset_creates_and_replaces_only_private_generation() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        fs::write(&deck, b"source deck").unwrap();
        let preview = OutputRoot::new(
            &dir.path().join(super::super::PREVIEW_CACHE),
            &[BuildInput::File(deck.clone())],
        )
        .unwrap();
        let cache = CacheRoot::preview_generation(&preview, 0).unwrap();
        cache.reset().unwrap();
        let root = cache.as_output();
        assert!(root.path().is_dir());
        fs::create_dir(root.join("stale")).unwrap();
        fs::write(root.join("stale/file.bin"), b"stale output").unwrap();
        let sibling = preview.join("sibling.bin");
        fs::write(&sibling, b"keep sibling").unwrap();
        cache.reset().unwrap();
        assert!(root.path().is_dir());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        assert_eq!(fs::read(&deck).unwrap(), b"source deck");
        assert_eq!(fs::read(&sibling).unwrap(), b"keep sibling");
    }

    #[test]
    fn cache_root_refuses_author_chosen_output_directory() {
        let dir = tempfile::tempdir().unwrap();
        let output = OutputRoot::new(&dir.path().join("handout"), &[]).unwrap();
        assert!(CacheRoot::preview_generation(&output, 0).is_err());
        assert!(!output.path().exists());
    }

    #[test]
    fn shallow_asset_roots_allow_nested_workspaces() {
        let dir = tempfile::tempdir().unwrap();
        let slides = dir.path().join("slides");
        fs::create_dir(&slides).unwrap();
        fs::write(
            dir.path().join("main.html"),
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        fs::write(slides.join("theme.css"), ".peitho-slide { color: black; }").unwrap();
        fs::write(slides.join("local.sublime-syntax"), "%YAML 1.2\n---\nname: Local\nfile_extensions: [local]\nscope: source.local\ncontexts:\n  main: []\n").unwrap();
        let deck = slides.join("deck.md");
        fs::write(
            &deck,
            "---\nlayouts: ..\ncss: .\nsyntaxes: .\n---\n# Source\n",
        )
        .unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        for name in [
            "dist",
            "html",
            ".peitho/present-cache",
            ".peitho/preview-cache",
            "pdf-workspace",
            "lint-workspace",
        ] {
            let out = slides.join(name);
            assert!(
                OutputRoot::new(&out, &artifacts.input_paths).is_ok(),
                "shallow roots must permit {}",
                out.display()
            );
            assert!(!out.exists());
        }
    }

    #[test]
    fn nonexistent_path_beneath_a_file_does_not_break_output_validation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        fs::write(&file, b"file").unwrap();
        let impossible_input = file.join("missing/b.png");
        let out = dir.path().join("out");
        assert!(OutputRoot::new(&out, &[BuildInput::File(impossible_input)]).is_ok());
        assert!(!out.exists());
    }

    #[test]
    fn output_file_writes_normal_pdf_destination_inside_shallow_root() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let source = "---\ncss: .\n---\n# Source\n";
        fs::write(&deck, source).unwrap();
        let css = b".peitho-slide { color: black; }";
        fs::write(dir.path().join("theme.css"), css).unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        let path = dir.path().join("handout.pdf");
        let output = OutputFile::new(&path, &artifacts.input_paths).unwrap();
        let pdf = b"%PDF-1.7\nexample bytes";
        output.write(pdf).unwrap();
        assert_eq!(fs::read(output.path()).unwrap(), pdf);
        assert_eq!(fs::read_to_string(&deck).unwrap(), source);
        assert_eq!(fs::read(dir.path().join("theme.css")).unwrap(), css);
    }

    #[cfg(unix)]
    #[test]
    fn output_file_refuses_canonical_alias_of_input() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        fs::write(&deck, "# Source\n").unwrap();
        let alias = dir.path().join("handout.pdf");
        symlink("deck.md", &alias).unwrap();
        let artifacts = crate::build_artifacts(&deck).unwrap();
        assert!(OutputFile::new(&alias, &artifacts.input_paths).is_err());
        assert_eq!(fs::read_to_string(&deck).unwrap(), "# Source\n");
        assert_eq!(fs::read_link(&alias).unwrap(), Path::new("deck.md"));
    }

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
        assert!(OutputRoot::new(&alias, &[BuildInput::File(input)]).is_err());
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
