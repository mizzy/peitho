# ECMA-376 schemas for offline PowerPoint package tests

<!-- constrained-by ../../../../docs/plans/2026-12-02-editable-pptx-export.md#4-vendor-ecma-376-schemas-and-enforce-offline-xsd-validation -->

The [package checker](../support/pptx_package.rs) validates generated XML with
xmllint and accepts core properties only when they match its byte literal.
The [tests](../pptx_xsd.rs) cover the minimal and zero-slide design fixtures,
invalid child order, OPC parts, DrawingML, extended properties, unknown roots,
combined diagnostics, missing xmllint, skipped schema imports, and schema
checksums. No Rust dependency was added.

## Upstream archives and manifest

Downloaded from the official sources on 2026-12-02. The complete nested archives
are retained unchanged: 26 Transitional schemas and all four OPC schemas,
totaling 950,698 bytes. No upstream bytes, line endings, declarations, or
annotations were changed. [.gitattributes](.gitattributes) disables Git newline
conversion for this entire directory and marks XSDs as vendored.

| Local directory | Official archive URL | Archive SHA-256 | Nested member | Nested member SHA-256 |
| --- | --- | --- | --- | --- |
| transitional/ | [ECMA-376-4_5th_edition_december_2016.zip](https://ecma-international.org/wp-content/uploads/ECMA-376-4_5th_edition_december_2016.zip) | `bd25da1109f73762356596918bf5ff8b74a1331642dba5f1c1d1dfc6bed34ecd` | `OfficeOpenXML-XMLSchema-Transitional.zip` | `d34187520749998af306faf1b730e568b0ca6d88ad24638a407c0a9bb4ca04fc` |
| opc/ | [ECMA-376-2_5th_edition_december_2021.zip](https://ecma-international.org/wp-content/uploads/ECMA-376-2_5th_edition_december_2021.zip) | `1d489dc491168ea1f9e9a59063acc8dd5f02b4ad1d21aa7ec19ba9a58d020c70` | `OpenPackagingConventions-XMLSchema.zip` | `e5a0a7c1f43ac8b8f66d850f48545c2ead09f6d632bb8539fab79962c7fd55df` |

Each local schema's upstream member path is the corresponding nested archive
member above, followed by `!` and its filename without the local directory.
Archive hashes cover downloaded bytes; per-file hashes of extracted bytes live
in [SHA256SUMS](SHA256SUMS).

The checksum test covers only direct-child XSD files in transitional/ and opc/.
Every schema on disk must be listed and match, and every listed schema must
exist. OS metadata, editor swap files, and local README/catalog/license files
are outside the checksum inventory. Added, missing, or changed schemas fail.
To audit upstream bytes, verify the outer and nested archive hashes and compare
each member with its local file. Never edit a standard schema to accommodate
exporter output.

## Offline validation

xmllint is required. Ubuntu: `sudo apt-get install libxml2-utils`. macOS includes
`/usr/bin/xmllint`; Homebrew also provides `brew install libxml2`. A missing
executable is a failure with installation help. Today only the `test` CI job
runs the XSD tests. The `e2e` job installs libxml2-utils for the ignored export
matrix that Task 18 adds.

Positive packages use assert_package_valid(bytes), combining structural and XSD
validation. Other crates use assert_package_valid_with(bytes, schema_root) with
an explicit absolute root; the core wrapper supplies tests/ooxml-xsd through
CARGO_MANIFEST_DIR. Both halves remain callable for mutation tests through
assert_package_structure and assert_package_xsd / assert_package_xsd_with.
XSD alone accepts any PresentationML global element as a root; the structural
half pins each part's root. XML declaration encodings, when present, must be
UTF-8 (case-insensitive).
The checker extracts XML into a temporary directory and invokes
`xmllint --nonet --noout --schema SCHEMA PART` for each part. It sets
XML_CATALOG_FILES on each child process to the absolute file URI of the empty
OASIS [catalog.xml](catalog.xml). Validation stays offline because of --nonet
plus local relative schemaLocations in hash-pinned files. The empty catalog
only displaces the system catalog so a missing local file can never be resolved
from the machine. The environment of parallel tests is unchanged.

A part passes only if xmllint exits 0 and its stderr is exactly
`<extracted path> validates\n`. Any other stderr, including an import warning
followed by a success line, records a failure with the complete stderr.
Diagnostics retain every parse, namespace, literal, and XSD failure, with ZIP
paths and xmllint stderr. Binary PNG/JPEG/GIF media are identified by content
type, falling back to their extensions when damaged content types cannot
identify them. XML and relationship entries are always checked.

| Root namespace | Schema |
| --- | --- |
| PresentationML or DrawingML main | [pml.xsd](transitional/pml.xsd) |
| Office document extended properties | [shared-documentPropertiesExtended.xsd](transitional/shared-documentPropertiesExtended.xsd) |
| OPC content types | [opc-contentTypes.xsd](opc/opc-contentTypes.xsd) |
| OPC relationships | [opc-relationships.xsd](opc/opc-relationships.xsd) |

The import closure of pml.xsd needs no location-less import: all its dependencies
use local relative schemaLocation values. No validation driver is used.
The complete archives retain unused vocabularies too; WordprocessingML roots,
all other unrecognized namespaces, and absent namespaces are rejected.

The sole exception is docProps/core.xml. For every package, the checker accepts
it only when its entire byte sequence equals the checker-owned literal,
including namespaces and constant metadata. Any difference records a failure
naming the part. The pptx_core_properties_are_literal test covers both fixtures
and a one-character mutation. The complete OPC archive retains
opc-coreProperties.xsd, but it is never compiled; no Dublin Core schemas are
vendored or fetched.

The direct pml.xsd validation and empty catalog were verified locally with macOS
`/usr/bin/xmllint`, libxml 2.9.13. Run from the repository root:

```sh
cargo test -p peitho-core --test pptx_xsd
cargo test -p peitho-core pptx_core_properties_are_literal
```

## Test data and license

peitho-core is not published and embeds repository files outside the crate.
These schemas are test data read at runtime; production code does not embed or
parse them. Rust formatting and linting operate only on the Rust checker and
tests.

The schemas use [Ecma's text copyright license, version 1](LICENSE-ECMA.txt),
separately from Peitho's MIT license. The notice covers the 2016 and 2021 editions
and reproduces the license and disclaimer from the
[official policy](https://www.ecma-international.org/wp-content/uploads/Ecma_text_copyright_policy_version_1.pdf).
The local catalog, manifest, and tests are Peitho code under the repository's
MIT license.
