# ECMA-376 schemas for offline PowerPoint package tests

<!-- constrained-by ../../../../docs/plans/2026-12-02-editable-pptx-export.md#4-vendor-ecma-376-schemas-and-enforce-offline-xsd-validation -->

The [package checker](../support/pptx_package.rs) validates every generated XML
part with xmllint using these unmodified upstream schemas. The [tests](../pptx_xsd.rs)
cover the shared minimal and zero-slide design fixtures, schema-invalid child
order, DrawingML, extended properties, both OPC part kinds, unknown root
namespaces, missing xmllint, and checksums. No Rust dependency was added.

## Upstream archives and manifest

Downloaded from the official sources on 2026-12-02. The complete nested XSD
archives are retained: 26 Transitional schemas and all four OPC schemas. The
W3C XML-namespace schema completes their XML-attribute imports. These 31 upstream
files total 959,536 bytes. No upstream bytes, line endings, declarations, or
annotations were changed. [.gitattributes](.gitattributes) prevents Git newline
conversion.

Each P4/P2 file's upstream member path is the nested archive member below,
followed by `!` and the file's member column in the file manifest. Archive hashes
cover the downloaded bytes; file hashes cover the extracted bytes.

| Source | Official archive URL | Archive SHA-256 | Nested member | Nested member SHA-256 |
| --- | --- | --- | --- | --- |
| P4 | [ECMA-376-4_5th_edition_december_2016.zip](https://ecma-international.org/wp-content/uploads/ECMA-376-4_5th_edition_december_2016.zip) | `bd25da1109f73762356596918bf5ff8b74a1331642dba5f1c1d1dfc6bed34ecd` | `OfficeOpenXML-XMLSchema-Transitional.zip` | `d34187520749998af306faf1b730e568b0ca6d88ad24638a407c0a9bb4ca04fc` |
| P2 | [ECMA-376-2_5th_edition_december_2021.zip](https://ecma-international.org/wp-content/uploads/ECMA-376-2_5th_edition_december_2021.zip) | `1d489dc491168ea1f9e9a59063acc8dd5f02b4ad1d21aa7ec19ba9a58d020c70` | `OpenPackagingConventions-XMLSchema.zip` | `e5a0a7c1f43ac8b8f66d850f48545c2ead09f6d632bb8539fab79962c7fd55df` |

W3C source: [https://www.w3.org/2009/01/xml.xsd](https://www.w3.org/2009/01/xml.xsd), SHA-256
`cc701736c42cc64126fad063bb95f94484b5de3b5f808a86ea098b0957aff829`. This is the dated,
stable version of the XML-namespace schema.

### File manifest

| Local file | Source | Upstream member | SHA-256 |
| --- | --- | --- | --- |
| `transitional/dml-chart.xsd` | P4 | `dml-chart.xsd` | `4de4390a26e7e44e682ed98b39872cce2620f807f5b0de421567a43f74526388` |
| `transitional/dml-chartDrawing.xsd` | P4 | `dml-chartDrawing.xsd` | `3fd0586f2637b98bb9886f0e0b67d89e1cc987c2d158cc7deb5f5b9890ced412` |
| `transitional/dml-diagram.xsd` | P4 | `dml-diagram.xsd` | `809f77f658f71e10f5cfbf99e25c895a23a4e62c81210b59a2fe8c7fb24849d2` |
| `transitional/dml-lockedCanvas.xsd` | P4 | `dml-lockedCanvas.xsd` | `5cb76dabd8b97d1e9308a1700b90c20139be4d50792d21a7f09789f5cccd6026` |
| `transitional/dml-main.xsd` | P4 | `dml-main.xsd` | `6978ba7e889070b0c3cb5b546b23e5a6c3516134afc53b87a21f482ca33f3858` |
| `transitional/dml-picture.xsd` | P4 | `dml-picture.xsd` | `5d389d42befbebd91945d620242347caecd3367f9a3a7cf8d97949507ae1f53c` |
| `transitional/dml-spreadsheetDrawing.xsd` | P4 | `dml-spreadsheetDrawing.xsd` | `b4532b6d258832953fbb3ee4c711f4fe25d3faf46a10644b2505f17010d01e88` |
| `transitional/dml-wordprocessingDrawing.xsd` | P4 | `dml-wordprocessingDrawing.xsd` | `2dbfd4719505bf39b568005994a433997cbeac59cebc9d4867d564c94e9ba03a` |
| `transitional/pml.xsd` | P4 | `pml.xsd` | `39c6396b7b1f096885c3ceba5dab30e3ee14291c45a1d6fa6038ec4db69d88d0` |
| `transitional/shared-additionalCharacteristics.xsd` | P4 | `shared-additionalCharacteristics.xsd` | `3c6709101c6aaa82888df5d8795c33f9e857196790eb320d9194e64be2b6bdd8` |
| `transitional/shared-bibliography.xsd` | P4 | `shared-bibliography.xsd` | `0b364451dc36a48dd6dae0f3b6ada05fd9b71e5208211f8ee5537d7e51a587e2` |
| `transitional/shared-commonSimpleTypes.xsd` | P4 | `shared-commonSimpleTypes.xsd` | `48675c4f82f6b097434d4b7e313635b790257cca58fa90dd0e8f19c9affa18ed` |
| `transitional/shared-customXmlDataProperties.xsd` | P4 | `shared-customXmlDataProperties.xsd` | `0ef4bb354ff44b923564c4ddbdda5987919d220225129ec94614a618ceafc281` |
| `transitional/shared-customXmlSchemaProperties.xsd` | P4 | `shared-customXmlSchemaProperties.xsd` | `0d103b99a4a8652f8871552a69d42d2a3760ac6a5e3ef02d979c4273257ff6a4` |
| `transitional/shared-documentPropertiesCustom.xsd` | P4 | `shared-documentPropertiesCustom.xsd` | `9c085407751b9061c1f996f6c39ce58451be22a8d334f09175f0e89e42736285` |
| `transitional/shared-documentPropertiesExtended.xsd` | P4 | `shared-documentPropertiesExtended.xsd` | `bc92e36ccd233722d4c5869bec71ddc7b12e2df56059942cce5a39065cc9c368` |
| `transitional/shared-documentPropertiesVariantTypes.xsd` | P4 | `shared-documentPropertiesVariantTypes.xsd` | `7b5b7413e2c895b1e148e82e292a117d53c7ec65b0696c992edca57b61b4a74b` |
| `transitional/shared-math.xsd` | P4 | `shared-math.xsd` | `132e44dc10f2959e3f585584e5d82e7b2e329691e3010646e497710bd9774152` |
| `transitional/shared-relationshipReference.xsd` | P4 | `shared-relationshipReference.xsd` | `12264f3c03d738311cd9237d212f1c07479e70f0cbe1ae725d29b36539aef637` |
| `transitional/sml.xsd` | P4 | `sml.xsd` | `495debc8fa967b77ed37799747b049832f2c95b2ecdb9f19ddcd68f8c9f96ab9` |
| `transitional/vml-main.xsd` | P4 | `vml-main.xsd` | `335e9ecd40bb594ec4b916ac8c7b9eead4e16fe1b79f9d4105fdb1c43b66bb1c` |
| `transitional/vml-officeDrawing.xsd` | P4 | `vml-officeDrawing.xsd` | `585bedc1313b40888dcc544cb74cd939a105ee674f3b1d3aa1cc6d34f70ff155` |
| `transitional/vml-presentationDrawing.xsd` | P4 | `vml-presentationDrawing.xsd` | `133c9f64a5c5d573b78d0a474122b22506d8eadb5e063f67cdbbb8fa2f161d0e` |
| `transitional/vml-spreadsheetDrawing.xsd` | P4 | `vml-spreadsheetDrawing.xsd` | `6bdeb169c3717eb01108853bd9fc5a3750fb1fa5b82abbdd854d49855a40f519` |
| `transitional/vml-wordprocessingDrawing.xsd` | P4 | `vml-wordprocessingDrawing.xsd` | `475dcae1e7d1ea46232db6f8481040c15e53a52a3c256831d3df204212b0e831` |
| `transitional/wml.xsd` | P4 | `wml.xsd` | `0f7784b36ddc42950e5ff354cd608b83b60e4de39325d5568913f1225365029b` |
| `opc/opc-contentTypes.xsd` | P2 | `opc-contentTypes.xsd` | `49ec1c03440a9b5590e69acdf92b200fe133697de0b05f43a129fb94d1885026` |
| `opc/opc-coreProperties.xsd` | P2 | `opc-coreProperties.xsd` | `69688ea15f82a870053b9a60c79359063dbcfeec9cdabafabad51a53934bc35b` |
| `opc/opc-digSig.xsd` | P2 | `opc-digSig.xsd` | `ee7e7e1b9a1340536e25e87c8650a2b90a43b0e67d02d6746cd430048b3c1439` |
| `opc/opc-relationships.xsd` | P2 | `opc-relationships.xsd` | `607ffb6879cf5d5d765bfdfb2548f3f427ea964ddee6d08a15f0dc781749866d` |
| `w3c/xml.xsd` | W3C | direct download | `cc701736c42cc64126fad063bb95f94484b5de3b5f808a86ea098b0957aff829` |

[SHA256SUMS](SHA256SUMS) additionally covers the licenses, this manifest, Git
attributes, catalog, and validation driver. The checksum test checks every hash
and requires that the inventory matches every file in this directory except
SHA256SUMS itself. To audit upstream bytes, download the two outer archives,
verify their hashes, open the named nested archive, and compare every member
with its local file. Never edit a standard schema to accommodate exporter output.

## Offline validation

[xmllint](https://gnome.pages.gitlab.gnome.org/libxml2/xmllint.html) is required.
Ubuntu: `sudo apt-get install libxml2-utils`. macOS includes `/usr/bin/xmllint`;
Homebrew also provides `brew install libxml2`. A missing executable is a test
failure with installation help.

The checker extracts XML into a temporary directory and invokes
`xmllint --nonet --noout --schema SCHEMA PART` for each part. It sets
XML_CATALOG_FILES on each child process to the absolute file URI of
[catalog.xml](catalog.xml), so validation neither relies on the current directory
nor changes the environment of parallel tests. Diagnostics include the ZIP path
and xmllint's stderr. Binary PNG/JPEG/GIF media are identified by content type;
XML and relationship entries are always checked, including XML in a media directory.

| Root namespace | Schema |
| --- | --- |
| PresentationML or DrawingML main | [validate-presentation.xsd](validate-presentation.xsd) |
| Office document extended properties | [shared-documentPropertiesExtended.xsd](transitional/shared-documentPropertiesExtended.xsd) |
| OPC content types | [opc-contentTypes.xsd](opc/opc-contentTypes.xsd) |
| OPC relationships | [opc-relationships.xsd](opc/opc-relationships.xsd) |

Every other root namespace, including an absent namespace, fails. The sole
exception is `docProps/core.xml` with its expected core-properties root. The
pptx_core_properties_are_literal test pins that entire part byte-for-byte,
including namespaces and constant metadata, for both fixtures. The complete OPC
archive retains opc-coreProperties.xsd, but the checker never compiles it and
no Dublin Core schemas are vendored or fetched.

The separate driver imports the local XML-namespace schema before
WordprocessingML and its shared math import, then imports PresentationML and its
DrawingML closure. These standard schemas import XML attributes without
schemaLocation. A namespace catalog entry alone does not make libxml2 load such
an import; the driver's explicit schemaLocation makes those attributes available
without modifying the upstream schemas or relaxing their constraints. All other
imports in this validation graph already use local relative paths.

Schema validation was verified locally with macOS `/usr/bin/xmllint` (libxml
2.9.13) and Ubuntu 24.04's libxml2-utils (libxml 2.9.14, package
2.9.14+dfsg-1.3ubuntu3.10) in a container. Both validated all 26 XML/relationship
parts of the minimal fixture and all 18 of the zero-slide fixture, and rejected
all six schema-invalid mutations (child order, both OPC kinds including a
non-root relationship part, DrawingML, and extended properties). Both used the
driver's explicit local imports and XML_CATALOG_FILES set to the local catalog;
neither relies on xmllint's SGML-oriented --catalogs option. Both CI jobs that run
workspace tests install libxml2-utils.

Run from the repository root:

```sh
cargo test -p peitho-core --test pptx_xsd
cargo test -p peitho-core pptx_core_properties_are_literal
```

The schemas are test data, read at runtime; production code does not embed or
parse them. Rust formatting and linting operate only on the Rust checker/tests.

## Licenses and notices

The Ecma schemas use [Ecma's text copyright license, version 1](LICENSE-ECMA.txt),
separately from Peitho's MIT license. The notice covers the 2016 and 2021
editions and reproduces the license and disclaimer from the
[official policy](https://www.ecma-international.org/wp-content/uploads/Ecma_text_copyright_policy_version_1.pdf).
The unmodified XML-namespace schema and its annotations are W3C material;
[LICENSE-W3C.txt](LICENSE-W3C.txt) preserves its copyright notice and the W3C
Software and Document License. The local catalog, driver, manifest, and tests are
Peitho code under the repository's MIT license.
