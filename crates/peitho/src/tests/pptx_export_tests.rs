use super::*;
use peitho_core::pptx::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    measure::{InvalidMeasurement, MeasurementLocation},
    InvalidImageBytes, PackageBuildError, PptxOutput,
};

#[cfg(unix)]
fn export_error_report(error: miette::Report, kind: CdpExportKind) -> miette::Report {
    let mut process = CdpChromeProcess::spawn(
        Path::new("/bin/sh"),
        &[OsString::from("-c"), OsString::from("exit 0")],
        kind,
    )
    .unwrap();
    cdp_export_error(&mut process, error, kind)
}

#[cfg(unix)]
#[test]
fn cdp_export_errors_without_inner_help_keep_exact_export_help() {
    for (kind, expected) in [
        (CdpExportKind::Pdf, "if an export workspace was kept, inspect its pdf.html and the Chrome stderr above"),
        (CdpExportKind::Og, "inspect the Chrome stderr above; check the selected slide for layout script errors and fonts or images that failed to load"),
        (CdpExportKind::Pptx, "if an export workspace was kept, inspect its pptx-measure.html, assets and the Chrome stderr above"),
    ] {
        let error = export_error_report(miette::miette!("capture failed"), kind);
        assert_eq!(error.help().unwrap().to_string(), expected);
    }
}

#[cfg(unix)]
#[test]
fn cdp_export_errors_prepend_inner_help_once_before_exact_export_help() {
    for (kind, expected) in [
        (CdpExportKind::Pdf, "PDF flattening readiness must appear in data-peitho-pdf-flattened before the export deadline\nif an export workspace was kept, inspect its pdf.html and the Chrome stderr above"),
        (CdpExportKind::Og, "OG capture readiness must appear in data-peitho-og-ready before the export deadline\ninspect the Chrome stderr above; check the selected slide for layout script errors and fonts or images that failed to load"),
        (CdpExportKind::Pptx, "PPTX measurement readiness must appear in data-peitho-pptx-ready before the export deadline\nif an export workspace was kept, inspect its pptx-measure.html, assets and the Chrome stderr above"),
    ] {
        let help = expected.split_once('\n').unwrap().0;
        let error = export_error_report(miette::miette!(help = help, "readiness timed out"), kind);
        assert_eq!(error.help().unwrap().to_string(), expected);
    }
}

#[test]
fn pptx_post_capture_failures_keep_location_and_workspace_without_blaming_chrome() {
    let location = MeasurementLocation::Fragment {
        key: "intro".into(),
        step: 2,
        slot: "body".into(),
        line: Some(7),
        fragment: "body:0".into(),
    };
    let errors = [
        pptx_package_error(PackageBuildError::Image(InvalidImageBytes::Read {
            location: location.clone(),
            source: peitho_core::ResolvedImagePath::from_hashed_asset(
                "0123456789abcdef",
                "picture.png",
            )
            .unwrap(),
            error: io::Error::other("image read sentinel"),
        })),
        pptx_package_error(PackageBuildError::Design(peitho_core::BuildError::new(
            peitho_core::error::ErrorKind::Layout,
            Some(7),
            "invalid presentation design",
            "check the layout",
        ))),
        Err::<(), _>(io::Error::other("output write sentinel"))
            .into_diagnostic()
            .unwrap_err(),
    ];
    for (index, error) in errors.into_iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().to_path_buf();
        let error = keep_workspace_for_error(tmp, pptx_export_error(error));
        let message = error.to_string();
        assert!(
            message.starts_with("PPTX export failed\ncaused by:"),
            "{message}"
        );
        assert!(!message.contains("Chrome"), "{message}");
        if index == 0 {
            assert_eq!(
                message.matches(&location.to_string()).count(),
                1,
                "{message}"
            );
            assert!(error.chain().any(|source| source.is::<InvalidImageBytes>()));
            assert!(error.chain().any(|source| source.is::<io::Error>()));
        }
        let help = error.help().unwrap().to_string();
        if index == 1 {
            assert_eq!(message.matches("line 7:").count(), 1, "{message}");
            assert_eq!(
                help,
                format!(
                    "check the layout\nworkspace kept at {}",
                    workspace.display()
                )
            );
        } else {
            assert_eq!(help, format!("workspace kept at {}", workspace.display()));
            if index == 2 {
                assert!(message.contains("output write sentinel"), "{message}");
            }
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}

#[test]
fn pptx_command_parses_default_and_explicit_paths() {
    for (args, expected_input, expected_out) in [
        (vec!["peitho", "export", "pptx"], "deck.md", None),
        (
            vec![
                "peitho",
                "export",
                "pptx",
                "slides/talk.md",
                "-o",
                "handout.pptx",
            ],
            "slides/talk.md",
            Some("handout.pptx"),
        ),
    ] {
        let cli = Cli::try_parse_from(args).unwrap();
        let Command::Export {
            command: ExportCommand::Pptx { input, out },
        } = cli.command
        else {
            panic!("expected export pptx");
        };
        assert_eq!(input, PathBuf::from(expected_input));
        assert_eq!(out, expected_out.map(PathBuf::from));
    }
}

#[test]
fn pptx_output_renders_diagnostics_once_in_order_before_writing() {
    struct Sink<'a>(&'a RefCell<Vec<u8>>);
    impl Write for Sink<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
        let diagnostics = vec![
            CaptureDiagnostic {
                location: MeasurementLocation::Slot {
                    key: "intro".into(),
                    step: 0,
                    slot: "body".into(),
                },
                kind: DiagnosticKind::RasterizedFragment { reason: None },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::CustomFont {
                    family: "Example Font".into(),
                },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::NotesBody {
                    key: "intro".into(),
                    step: 0,
                },
                kind: DiagnosticKind::ForbiddenXmlCharacters {
                    characters: vec!['\u{b}'],
                },
            },
        ];
        let expected = diagnostics
            .iter()
            .map(|diagnostic| {
                format!(
                    "{}\n",
                    peitho::labels::render_pptx_diagnostic(diagnostic, style)
                )
            })
            .collect::<String>();
        let rendered = RefCell::new(Vec::new());
        let writes = Cell::new(0);
        write_pptx_output(
            PptxOutput {
                bytes: b"complete package".to_vec(),
                diagnostics,
            },
            style,
            &mut Sink(&rendered),
            |bytes| {
                assert_eq!(&*rendered.borrow(), expected.as_bytes());
                assert_eq!(bytes, b"complete package");
                writes.set(writes.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(writes.get(), 1);
        assert_eq!(&*rendered.borrow(), expected.as_bytes());
    }
}

#[test]
fn pptx_diagnostic_sink_failure_prevents_writing() {
    struct BrokenSink;
    impl Write for BrokenSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("diagnostic sink failed"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let output = PptxOutput {
        bytes: vec![1],
        diagnostics: vec![CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        }],
    };
    let error = write_pptx_output(output, LabelStyle::PLAIN, &mut BrokenSink, |_| {
        panic!("must not write after failing to render diagnostics")
    })
    .unwrap_err();
    assert!(error.to_string().contains("diagnostic sink failed"));
}

#[test]
fn pptx_package_design_errors_keep_help_separate_for_label_styling() {
    let error = peitho_core::BuildError::new(
        peitho_core::error::ErrorKind::Layout,
        Some(7),
        "invalid presentation design",
        "check the layout",
    );
    let report = pptx_package_error(PackageBuildError::Design(error));
    assert_eq!(report.to_string(), "line 7: invalid presentation design");
    assert_eq!(report.help().unwrap().to_string(), "check the layout");
    assert!(report
        .chain()
        .any(|source| source.is::<PackageBuildError>()));
    assert!(report
        .chain()
        .any(|source| source.is::<peitho_core::BuildError>()));
}

#[cfg(unix)]
#[test]
fn pptx_located_errors_survive_export_and_retained_workspace_wrappers() {
    let location = MeasurementLocation::Fragment {
        key: "intro".into(),
        step: 2,
        slot: "body".into(),
        line: Some(7),
        fragment: "body:0".into(),
    };
    let invalid = InvalidMeasurement {
        location: location.clone(),
        message: "missing box".into(),
        help: Some("check the layout".into()),
    };
    let image = InvalidImageBytes::Read {
        location: location.clone(),
        source: peitho_core::ResolvedImagePath::from_hashed_asset(
            "0123456789abcdef",
            "picture.png",
        )
        .unwrap(),
        error: io::Error::other("image read sentinel"),
    };
    let errors = [
        cdp::measurement_error(invalid),
        pptx_package_error(PackageBuildError::Image(image)),
    ];
    for (index, error) in errors.into_iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().to_path_buf();
        let (error, headline) = if index == 0 {
            (
                export_error_report(error, CdpExportKind::Pptx),
                "Chrome PPTX export failed\ncaused by:",
            )
        } else {
            (pptx_export_error(error), "PPTX export failed\ncaused by:")
        };
        let error = keep_workspace_for_error(tmp, error);
        assert_eq!(error.to_string().matches(&location.to_string()).count(), 1);
        assert!(error.to_string().starts_with(headline));
        if index == 0 {
            assert!(error
                .chain()
                .any(|source| source.is::<InvalidMeasurement>()));
            assert!(error
                .help()
                .unwrap()
                .to_string()
                .contains("check the layout"));
        } else {
            assert!(error.chain().any(|source| source.is::<PackageBuildError>()));
            assert!(error.chain().any(|source| source.is::<InvalidImageBytes>()));
            assert!(error.chain().any(|source| source.is::<io::Error>()));
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}

#[test]
fn pptx_native_images_are_read_only_from_emitted_resolved_assets() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.png");
    fs::write(&source, b"source bytes").unwrap();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(workspace.join("assets")).unwrap();
    let path = peitho_core::ResolvedImagePath::from_hashed_asset("0123456789abcdef", "picture.png")
        .unwrap();
    fs::write(workspace.join(path.as_str()), b"emitted bytes").unwrap();
    let assets = [peitho_core::ResolvedImageAsset {
        source_abs: source.clone(),
        dist_rel: path.clone(),
    }];
    assert_eq!(
        read_pptx_asset(&workspace, &assets, &path).unwrap(),
        b"emitted bytes"
    );
    assert_eq!(
        read_pptx_asset(&workspace, &[], &path).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    #[cfg(unix)]
    {
        fs::remove_file(workspace.join(path.as_str())).unwrap();
        std::os::unix::fs::symlink(&source, workspace.join(path.as_str())).unwrap();
        assert_eq!(
            read_pptx_asset(&workspace, &assets, &path)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
