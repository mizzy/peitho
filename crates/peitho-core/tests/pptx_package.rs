use std::io::{Cursor, Read, Write};

use peitho_core::pptx::package::{MediaKind, Package, SplitXml};
use roxmltree::Document;
use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipArchive, ZipWriter};

#[path = "support/pptx_package.rs"]
mod support;

use support::assert_package_structure;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const THEME: &str = "<a:themeElements/>";
const NOTES_THEME: &str = "<a:themeElements/><a:extraClrSchemeLst/>";
const NOTES_MASTER: &str = "<p:cSld name=\"notes master\"/>";

fn make_package() -> Vec<u8> {
    Package::build(
        SplitXml::new("", "<p:sldSz cx=\"12192000\" cy=\"6858000\"/>"),
        THEME,
        NOTES_THEME,
        |_| NOTES_MASTER,
        |mut package| {
            let notes_master = package.notes_master();
            let master =
                package.add_master(|_| SplitXml::new("<p:cSld name=\"master\"/>", "<p:txStyles/>"));
            let first_layout = package.add_layout(master, |_| "<p:cSld name=\"first layout\"/>");
            let second_layout = package.add_layout(master, |_| "<p:cSld name=\"second layout\"/>");

            let mut shared_media = None;
            let first_slide = package.add_slide(second_layout, |body| {
                let (media, image_id) = body.add_media(b"shared image bytes", MediaKind::Png);
                shared_media = Some(media);
                let hyperlink_id = body.add_external_hyperlink(
                    &url::Url::parse("https://example.com/?a=1&b=\"two\"").unwrap(),
                );
                format!(
                    "<p:cSld name=\"first slide\"><a:blip r:embed=\"{image_id}\"/><a:hlinkClick r:id=\"{hyperlink_id}\"/></p:cSld>"
                )
            });
            package.add_slide(first_layout, |body| {
                let image_id = body.attach_media(shared_media.unwrap());
                // Reattaching to the same owner keeps the existing relationship.
                assert_eq!(body.attach_media(shared_media.unwrap()), image_id);
                format!("<p:cSld name=\"second slide\"><a:blip r:embed=\"{image_id}\"/></p:cSld>")
            });
            package.add_slide(second_layout, |_| "<p:cSld name=\"third slide\"/>");
            package
                .add_notes(first_slide, notes_master, |_| {
                    "<p:cSld name=\"speaker notes\"/>"
                })
                .unwrap();
            package.finish().unwrap()
        },
    )
}

fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            (file.name().to_owned(), content)
        })
        .collect()
}

fn zip_entries(entries: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&body).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn xml(entries: &[(String, Vec<u8>)], name: &str) -> String {
    String::from_utf8(
        entries
            .iter()
            .find(|entry| entry.0 == name)
            .unwrap()
            .1
            .clone(),
    )
    .unwrap()
}

fn change_xml(bytes: &[u8], name: &str, change: impl FnOnce(&str) -> String) -> Vec<u8> {
    let mut entries = entries(bytes);
    let entry = entries.iter_mut().find(|entry| entry.0 == name).unwrap();
    entry.1 = change(std::str::from_utf8(&entry.1).unwrap()).into_bytes();
    zip_entries(entries)
}

fn assert_rejected(bytes: &[u8], expected: &str) {
    let error = assert_package_structure(bytes).unwrap_err();
    assert!(
        error.contains(expected),
        "expected {expected:?}, got {error:?}"
    );
}

#[test]
fn pptx_package_derives_reachable_parts_and_identical_bytes() {
    let bytes = make_package();
    assert_eq!(bytes, make_package());
    assert_package_structure(&bytes).unwrap();

    let parts = entries(&bytes);
    let names: Vec<_> = parts.iter().map(|entry| entry.0.as_str()).collect();
    let mut sorted_names = names.clone();
    sorted_names.sort_unstable();
    assert_eq!(names, sorted_names);
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("ppt/media/"))
            .count(),
        1
    );
    assert!(names.contains(&"docProps/core.xml"));
    assert!(names.contains(&"docProps/app.xml"));
    for required in [
        "ppt/presProps.xml",
        "ppt/viewProps.xml",
        "ppt/tableStyles.xml",
    ] {
        assert!(names.contains(&required));
    }

    let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert!(archive.comment().is_empty());
    for index in 0..archive.len() {
        let entry = archive.by_index(index).unwrap();
        assert_eq!(entry.last_modified(), Some(DateTime::default()));
        assert_eq!(entry.unix_mode(), Some(0o100644));
        assert_eq!(entry.compression(), CompressionMethod::Deflated);
        assert!(entry.comment().is_empty());
        assert!(entry.extra_data().is_none_or(|extra| extra.is_empty()));
    }

    let presentation_rels = xml(&parts, "ppt/_rels/presentation.xml.rels");
    let presentation_rels = Document::parse(&presentation_rels).unwrap();
    let slides: Vec<_> = presentation_rels
        .descendants()
        .filter(|node| node.attribute("Type") == Some(&format!("{R}/slide")))
        .map(|node| {
            (
                node.attribute("Id").unwrap(),
                node.attribute("Target").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        slides.iter().map(|slide| slide.1).collect::<Vec<_>>(),
        [
            "slides/slide1.xml",
            "slides/slide2.xml",
            "slides/slide3.xml"
        ]
    );
    assert_eq!(
        presentation_rels
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
            .unwrap()
            .attribute("Target"),
        Some("theme/theme1.xml")
    );
    for (owner, theme) in [
        ("slideMasters/slideMaster1", 1),
        ("notesMasters/notesMaster1", 2),
    ] {
        let (directory, file) = owner.split_once('/').unwrap();
        let rels = xml(&parts, &format!("ppt/{directory}/_rels/{file}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        assert_eq!(
            rels.descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
                .unwrap()
                .attribute("Target"),
            Some(format!("../theme/theme{theme}.xml").as_str())
        );
    }
    for (theme, expected) in [(1, THEME), (2, NOTES_THEME)] {
        assert!(xml(&parts, &format!("ppt/theme/theme{theme}.xml")).contains(expected));
    }
    let presentation = xml(&parts, "ppt/presentation.xml");
    let presentation = Document::parse(&presentation).unwrap();
    assert_eq!(
        presentation
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        ["sldMasterIdLst", "notesMasterIdLst", "sldIdLst", "sldSz"]
    );
    let slide_ids: Vec<_> = presentation
        .descendants()
        .filter(|node| node.has_tag_name("sldId"))
        .map(|node| {
            (
                node.attribute("id").unwrap(),
                node.attribute((R, "id")).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        slide_ids.iter().map(|slide| slide.0).collect::<Vec<_>>(),
        ["256", "257", "258"]
    );
    assert_eq!(
        slide_ids.iter().map(|slide| slide.1).collect::<Vec<_>>(),
        slides.iter().map(|slide| slide.0).collect::<Vec<_>>()
    );
    let master_id = presentation
        .descendants()
        .find(|node| node.has_tag_name("sldMasterId"))
        .unwrap();
    assert_eq!(master_id.attribute("id"), Some("2147483648"));
    assert_eq!(
        presentation
            .descendants()
            .filter(|node| node.has_tag_name("notesMasterId"))
            .count(),
        1
    );

    let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
    let master = Document::parse(&master).unwrap();
    assert_eq!(
        master
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        ["cSld", "sldLayoutIdLst", "txStyles"]
    );
    assert_eq!(
        master
            .descendants()
            .filter(|node| node.has_tag_name("sldLayoutId"))
            .map(|node| node.attribute("id").unwrap())
            .collect::<Vec<_>>(),
        ["2147483649", "2147483650"]
    );
    for (slide, layout) in [(1, 2), (2, 1), (3, 2)] {
        let rels = xml(&parts, &format!("ppt/slides/_rels/slide{slide}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        let layout_rel = rels
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/slideLayout")))
            .unwrap();
        assert_eq!(
            layout_rel.attribute("Target"),
            Some(format!("../slideLayouts/slideLayout{layout}.xml").as_str())
        );
    }
    for slide in [1, 2] {
        let rels = xml(&parts, &format!("ppt/slides/_rels/slide{slide}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        let images: Vec<_> = rels
            .descendants()
            .filter(|node| node.attribute("Type") == Some(&format!("{R}/image")))
            .collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].attribute("Target"), Some("../media/image1.png"));
        let slide = xml(&parts, &format!("ppt/slides/slide{slide}.xml"));
        let slide = Document::parse(&slide).unwrap();
        assert_eq!(
            slide
                .descendants()
                .find(|node| node.has_tag_name("blip"))
                .unwrap()
                .attribute((R, "embed")),
            images[0].attribute("Id")
        );
    }
    let first_rels = xml(&parts, "ppt/slides/_rels/slide1.xml.rels");
    let first_rels = Document::parse(&first_rels).unwrap();
    let hyperlink = first_rels
        .descendants()
        .find(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .unwrap();
    assert_eq!(hyperlink.attribute("TargetMode"), Some("External"));
    assert_eq!(
        hyperlink.attribute("Target"),
        Some("https://example.com/?a=1&b=%22two%22")
    );

    let notes_rels = xml(&parts, "ppt/notesSlides/_rels/notesSlide1.xml.rels");
    let notes_rels = Document::parse(&notes_rels).unwrap();
    for (kind, target) in [
        ("slide", "../slides/slide1.xml"),
        ("notesMaster", "../notesMasters/notesMaster1.xml"),
    ] {
        assert_eq!(
            notes_rels
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/{kind}")))
                .unwrap()
                .attribute("Target"),
            Some(target)
        );
    }

    let without_content_type = change_xml(&bytes, "[Content_Types].xml", |body| {
        let document = Document::parse(body).unwrap();
        let range = document
            .descendants()
            .find(|node| node.attribute("Extension") == Some("png"))
            .unwrap()
            .range();
        let mut result = body.to_owned();
        result.replace_range(range, "");
        result
    });
    assert_rejected(&without_content_type, "content type");
    let without_media = zip_entries(
        parts
            .iter()
            .filter(|entry| entry.0 != "ppt/media/image1.png")
            .cloned()
            .collect(),
    );
    assert_rejected(&without_media, "missing target");
    let mut orphan = parts;
    orphan.push(("ppt/orphan.xml".into(), b"<orphan/>".to_vec()));
    assert_rejected(&zip_entries(orphan), "unreachable");
}

#[test]
fn pptx_package_allocates_distinct_master_and_layout_ids_in_creation_order() {
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            let first_master = package.add_master(|_| SplitXml::default());
            package.add_layout(first_master, |_| "<p:cSld/>");
            let second_master = package.add_master(|_| SplitXml::default());
            package.add_layout(second_master, |_| "<p:cSld/>");
            package.add_layout(first_master, |_| "<p:cSld/>");
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let ids = |part, tag| {
        let body = xml(&parts, part);
        Document::parse(&body)
            .unwrap()
            .descendants()
            .filter(|node| node.has_tag_name(tag))
            .map(|node| node.attribute("id").unwrap().parse::<u32>().unwrap())
            .collect::<Vec<_>>()
    };
    let masters = ids("ppt/presentation.xml", "sldMasterId");
    let first_layouts = ids("ppt/slideMasters/slideMaster1.xml", "sldLayoutId");
    let second_layouts = ids("ppt/slideMasters/slideMaster2.xml", "sldLayoutId");
    let all_ids: Vec<_> = masters
        .iter()
        .chain(&first_layouts)
        .chain(&second_layouts)
        .copied()
        .collect();
    let unique: std::collections::BTreeSet<_> = all_ids.iter().copied().collect();
    assert_eq!(unique.len(), all_ids.len(), "IDs must be package-wide");
    assert_eq!(masters, [2147483648, 2147483650]);
    assert_eq!(first_layouts, [2147483649, 2147483652]);
    assert_eq!(second_layouts, [2147483651]);
    for master in [1, 2] {
        let rels = xml(
            &parts,
            &format!("ppt/slideMasters/_rels/slideMaster{master}.xml.rels"),
        );
        let rels = Document::parse(&rels).unwrap();
        assert_eq!(
            rels.descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
                .unwrap()
                .attribute("Target"),
            Some("../theme/theme1.xml")
        );
    }
}

#[test]
fn pptx_package_checker_rejects_content_type_overrides_for_missing_parts() {
    let bytes = change_xml(&make_package(), "[Content_Types].xml", |body| {
        body.replace(
            "</Types>",
            "<Override PartName=\"/ppt/missing.xml\" ContentType=\"application/xml\"/></Types>",
        )
    });
    assert_rejected(
        &bytes,
        "content type Override names missing part: ppt/missing.xml",
    );
}

#[test]
fn pptx_package_checker_reports_empty_relationship_ids() {
    let bytes = change_xml(&make_package(), "_rels/.rels", |body| {
        body.replace("Id=\"rId1\"", "Id=\"\"")
    });
    assert_rejected(&bytes, "empty relationship id");
}

#[test]
fn pptx_package_deduplicates_media_by_bytes_and_kind() {
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            let mut shared_jpeg = None;
            let master = package.add_master(|body| {
                let (_, png) = body.add_media(b"same bytes", MediaKind::Png);
                let (jpeg, jpeg_id) = body.add_media(b"same bytes", MediaKind::Jpeg);
                assert_ne!(png, jpeg_id, "different kinds need distinct parts");
                shared_jpeg = Some(jpeg);
                assert_eq!(body.add_media(b"same bytes", MediaKind::Jpeg).1, jpeg_id);
                SplitXml::default()
            });
            package.add_layout(master, |body| {
                let attached = body.attach_media(shared_jpeg.unwrap());
                assert_eq!(body.add_media(b"same bytes", MediaKind::Jpeg).1, attached);
                body.add_media(b"different bytes", MediaKind::Png);
                "<p:cSld/>"
            });
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    assert_eq!(
        parts
            .iter()
            .filter(|entry| entry.0.starts_with("ppt/media/"))
            .map(|entry| (entry.0.as_str(), entry.1.as_slice()))
            .collect::<Vec<_>>(),
        [
            ("ppt/media/image1.png", b"same bytes".as_slice()),
            ("ppt/media/image2.jpeg", b"same bytes".as_slice()),
            ("ppt/media/image3.png", b"different bytes".as_slice()),
        ]
    );
}

#[test]
fn pptx_package_serializes_parsed_external_hyperlinks() {
    let targets = [
        url::Url::parse("https://example.com/a b/\u{0001}?a=1&b=\"two\"").unwrap(),
        url::Url::parse("mailto:speaker@example.com").unwrap(),
    ];
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            package.add_master(|body| {
                for target in &targets {
                    let id = body.add_external_hyperlink(target);
                    assert_eq!(body.add_external_hyperlink(target), id);
                }
                SplitXml::default()
            });
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let rels = xml(&parts, "ppt/slideMasters/_rels/slideMaster1.xml.rels");
    let rels = Document::parse(&rels).unwrap();
    let hyperlinks: Vec<_> = rels
        .descendants()
        .filter(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .collect();
    assert_eq!(hyperlinks.len(), targets.len());
    for (relationship, target) in hyperlinks.iter().zip(&targets) {
        assert_eq!(relationship.attribute("TargetMode"), Some("External"));
        assert_eq!(relationship.attribute("Target"), Some(target.as_str()));
    }
}

#[test]
fn pptx_package_serializes_the_design_without_slides() {
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            let master = package.add_master(|_| SplitXml::new("<p:cSld/>", ""));
            package.add_layout(master, |body| {
                let (_, image) = body.add_media(b"layout background", MediaKind::Png);
                format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>")
            });
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    assert!(!parts.iter().any(|entry| entry.0.starts_with("ppt/slides/")));
    let presentation = xml(&parts, "ppt/presentation.xml");
    let presentation = Document::parse(&presentation).unwrap();
    assert_eq!(
        presentation
            .descendants()
            .filter(|node| node.has_tag_name("sldId"))
            .count(),
        0
    );
}

#[test]
fn pptx_package_checker_rejects_duplicate_ids_escapes_and_unreachable_cycles() {
    let bytes = make_package();
    assert_rejected(
        &change_xml(&bytes, "_rels/.rels", |body| {
            body.replace("Id=\"rId2\"", "Id=\"rId1\"")
        }),
        "duplicate relationship id",
    );
    for target in ["../ppt/presentation.xml", "%2e%2e/ppt/presentation.xml"] {
        assert_rejected(
            &change_xml(&bytes, "_rels/.rels", |body| {
                body.replace(
                    "Target=\"ppt/presentation.xml\"",
                    &format!("Target=\"{target}\""),
                )
            }),
            "escapes",
        );
    }
    let mut cycle = entries(&bytes);
    for (name, target) in [("a", "b"), ("b", "a")] {
        cycle.push((format!("ppt/{name}.xml"), b"<orphan/>".to_vec()));
        cycle.push((format!("ppt/_rels/{name}.xml.rels"), format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/slide\" Target=\"{target}.xml\"/></Relationships>").into_bytes()));
    }
    assert_rejected(&zip_entries(cycle), "unreachable");

    // zip's name-indexed reader collapses duplicate central-directory entries.
    // Rename equal-length ZIP header names to exercise the independent guard.
    let mut duplicates = entries(&bytes);
    duplicates.push(("ppt/orphan1.xml".into(), b"<orphan/>".to_vec()));
    duplicates.push(("ppt/orphan2.xml".into(), b"<orphan/>".to_vec()));
    let mut duplicates = zip_entries(duplicates);
    let old = b"ppt/orphan2.xml";
    let new = b"ppt/orphan1.xml";
    for offset in 0..=duplicates.len() - old.len() {
        if &duplicates[offset..offset + old.len()] == old {
            duplicates[offset..offset + old.len()].copy_from_slice(new);
        }
    }
    assert_rejected(&duplicates, "duplicate part name");
}

#[test]
fn pptx_package_deduplicates_media_bytes_and_rejects_duplicate_notes() {
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            let master = package.add_master(|_| SplitXml::default());
            let layout = package.add_layout(master, |_| "<p:cSld/>");
            let slide = package.add_slide(layout, |body| {
                let (first, first_id) = body.add_media(b"same", MediaKind::Png);
                let (_, second_id) = body.add_media(b"same", MediaKind::Png);
                assert_eq!(first_id, second_id);
                assert_eq!(body.attach_media(first), first_id);
                "<p:cSld/>"
            });
            let notes_master = package.notes_master();
            package
                .add_notes(slide, notes_master, |_| "<p:cSld/>")
                .unwrap();
            assert!(package
                .add_notes(slide, notes_master, |_| -> &str {
                    panic!("duplicate notes must not call the body writer")
                })
                .is_err());
            package.add_slide(layout, |body| {
                body.add_media(b"same", MediaKind::Png);
                "<p:cSld/>"
            });
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    assert_eq!(
        entries(&bytes)
            .iter()
            .filter(|entry| entry.0.starts_with("ppt/media/"))
            .count(),
        1
    );
}

#[test]
fn pptx_package_declares_defaults_for_media_and_overrides_for_every_xml_part() {
    let media = [
        (MediaKind::Png, "png", "image/png"),
        (MediaKind::Jpeg, "jpeg", "image/jpeg"),
        (MediaKind::Gif, "gif", "image/gif"),
        (MediaKind::Svg, "svg", "image/svg+xml"),
        (MediaKind::Webp, "webp", "image/webp"),
    ];
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |_| NOTES_MASTER,
        |mut package| {
            package.add_master(|body| {
                for (kind, extension, _) in media {
                    body.add_media(extension.as_bytes(), kind);
                }
                SplitXml::default()
            });
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let types = xml(&parts, "[Content_Types].xml");
    let types = Document::parse(&types).unwrap();
    for (_, extension, content_type) in media {
        assert_eq!(
            types
                .descendants()
                .find(|node| node.attribute("Extension") == Some(extension))
                .unwrap()
                .attribute("ContentType"),
            Some(content_type)
        );
    }
    for extension in ["rels", "xml"] {
        assert!(types
            .descendants()
            .any(|node| node.attribute("Extension") == Some(extension)));
    }
    for (name, _) in parts
        .iter()
        .filter(|entry| entry.0.ends_with(".xml") && entry.0 != "[Content_Types].xml")
    {
        let part_name = format!("/{name}");
        let content_type = types
            .descendants()
            .find(|node| node.attribute("PartName") == Some(part_name.as_str()))
            .unwrap()
            .attribute("ContentType")
            .unwrap();
        assert!(content_type.starts_with("application/vnd.openxmlformats-"));
        assert!(content_type.ends_with("+xml"));
    }
    assert_eq!(
        parts
            .iter()
            .filter(|entry| entry.0.starts_with("ppt/media/"))
            .count(),
        media.len()
    );
}

#[test]
fn pptx_package_initial_parts_receive_owner_bound_relationship_ids() {
    let bytes = Package::build(
        SplitXml::default(),
        THEME,
        THEME,
        |body| {
            let (_, image) = body.add_media(b"notes master image", MediaKind::Png);
            format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>")
        },
        |package| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let notes = xml(&parts, "ppt/notesMasters/notesMaster1.xml");
    let notes = Document::parse(&notes).unwrap();
    let image_id = notes
        .descendants()
        .find(|node| node.has_tag_name("blip"))
        .unwrap()
        .attribute((R, "embed"))
        .unwrap();
    let rels = xml(&parts, "ppt/notesMasters/_rels/notesMaster1.xml.rels");
    let rels = Document::parse(&rels).unwrap();
    assert_eq!(
        rels.descendants()
            .find(|node| node.attribute("Id") == Some(image_id))
            .unwrap()
            .attribute("Target"),
        Some("../media/image1.png")
    );
}
