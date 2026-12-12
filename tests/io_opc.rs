use poirot_io::{
    IoError, XmlCodecError,
    opc::{OpcError, PackageInventory, resolve_target},
    read_workbook_bytes,
};
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};
fn inventory() -> PackageInventory {
    let mut parts = BTreeMap::new();
    for (path, xml) in [
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="doc" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="documents/book.xml"/></Relationships>"#,
        ),
        (
            "documents/_rels/book.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="cells" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../data/cells.xml"/><Relationship Id="styles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="../formats/custom.xml"/><Relationship Id="chart" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet" Target="../data/chart.xml"/></Relationships>"#,
        ),
        (
            "documents/book.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:links="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><workbookPr date1904="true"/><sheets><sheet name="Chart" sheetId="7" links:id="chart"/><sheet name="Values" sheetId="42" links:id="cells"/></sheets><definedNames><definedName name="Same" localSheetId="0">Chart!$A$1</definedName><definedName name="Same" localSheetId="1">Values!$A$1</definedName></definedNames></workbook>"#,
        ),
        (
            "data/cells.xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>17</v></c></row></sheetData></worksheet>"#,
        ),
        (
            "data/chart.xml",
            r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        ),
        (
            "formats/custom.xml",
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="0.000"/></numFmts><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="164"/></cellXfs></styleSheet>"#,
        ),
    ] {
        parts.insert(path.into(), xml.as_bytes().to_vec());
    }
    PackageInventory { parts }
}
fn bytes(p: PackageInventory) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in p.parts {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
#[test]
fn relocated_parts_alternate_prefix_and_skipped_scope_execute_correctly() {
    let p = inventory();
    let plan = p.plan().unwrap();
    assert_eq!(plan.workbook_part, "documents/book.xml");
    assert_eq!(plan.sheets[1].part, "data/cells.xml");
    let report = read_workbook_bytes::<poirot::model::Workbook>(&bytes(p)).unwrap();
    assert_eq!(report.date_system, poirot::model::DateSystem::Excel1904);
    assert_eq!(report.sheets().len(), 1);
    let sheet = &report.sheets()[0];
    assert_eq!(sheet.name(), "Values");
    let cell = sheet.get("A1").unwrap();
    assert_eq!(cell.unwrap().value, poirot::model::CellValue::Number(17.0));
    assert_eq!(cell.unwrap().style.number_format.as_deref(), Some("0.000"));
    assert_eq!(report.named_ranges.len(), 1);
    assert_eq!(report.named_ranges[0].sheet_scope, Some(0));
    assert!(
        report
            .file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|w| w.detail.contains("scoped to omitted sheet"))
    );
}

#[test]
fn workbook_sheet_list_ignores_extension_elements_and_preserves_order() {
    let mut p = inventory();
    let rels = p.parts.get_mut("documents/_rels/book.xml.rels").unwrap();
    *rels = String::from_utf8(rels.clone())
        .unwrap()
        .replace("relationships/chartsheet", "relationships/worksheet")
        .into_bytes();
    p.parts.insert(
        "data/chart.xml".into(),
        br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c><v>93</v></c></row></sheetData></worksheet>"#.to_vec(),
    );
    p.parts.insert(
        "documents/book.xml".into(),
        br#"<m:workbook xmlns:m="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:links="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:ext="urn:fixture">
            <m:sheets>
                <m:sheet name="Values" sheetId="42" links:id="cells"/>
                <m:sheet name="Second" sheetId="7" links:id="chart"/>
            </m:sheets>
            <m:extLst><m:ext uri="urn:fixture"><ext:metadata>
                <ext:sheet name="Foreign"/>
                <m:sheets><m:sheet name="Nested" sheetId="3" links:id="absent"/></m:sheets>
            </ext:metadata></m:ext></m:extLst>
        </m:workbook>"#
            .to_vec(),
    );
    let plan = p.plan().unwrap();
    assert_eq!(
        plan.sheets
            .iter()
            .map(|sheet| (sheet.source_index, sheet.name.as_str()))
            .collect::<Vec<_>>(),
        [(0, "Values"), (1, "Second")],
    );
    let book = read_workbook_bytes::<poirot::model::Workbook>(&bytes(p)).unwrap();
    assert_eq!(book.sheets().len(), 2);
    for (sheet, (name, value)) in book.sheets().iter().zip([("Values", 17.), ("Second", 93.)]) {
        assert_eq!(sheet.name(), name);
        assert_eq!(
            sheet.get("A1").unwrap().unwrap().value,
            poirot::model::CellValue::Number(value)
        );
    }
}

#[test]
fn workbook_sheet_list_rejects_wrong_namespaces_on_declared_elements() {
    for (original, replacement) in [
        ("<sheets>", r#"<sheets xmlns="urn:wrong">"#),
        ("<sheet name=", r#"<sheet xmlns="urn:wrong" name="#),
    ] {
        let mut p = inventory();
        let workbook = p.parts.get_mut("documents/book.xml").unwrap();
        *workbook = String::from_utf8(workbook.clone())
            .unwrap()
            .replacen(original, replacement, 1)
            .into_bytes();
        assert!(matches!(
            p.plan(),
            Err(IoError::Opc(OpcError::InvalidNamespace { path })) if path == "documents/book.xml"
        ));
        assert!(matches!(
            read_workbook_bytes::<poirot::model::Workbook>(&bytes(p)),
            Err(IoError::Opc(OpcError::InvalidNamespace { path })) if path == "documents/book.xml"
        ));
    }
}

#[test]
fn workbook_identity_decodes_escaped_names_with_visibility_and_local_scope() {
    use poirot::model::{SheetVisibility, Workbook};

    for encoded in ["A_x000D_B", "A&#13;B"] {
        let mut p = inventory();
        let workbook = p.parts.get_mut("documents/book.xml").unwrap();
        *workbook = String::from_utf8(workbook.clone())
            .unwrap()
            .replace(
                r#"name="Values" sheetId="42""#,
                &format!(r#"name="{encoded}" sheetId="42" state="hidden""#),
            )
            .replace(
                r#"name="Same" localSheetId="1""#,
                r#"name="Local_x005F_x000D_B" localSheetId="1""#,
            )
            .into_bytes();
        let plan = p.plan().unwrap();
        assert_eq!(plan.sheets[1].name, "A\rB");
        let book = read_workbook_bytes::<Workbook>(&bytes(p)).unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.name(), "A\rB");
        assert_eq!(sheet.presentation().visibility, SheetVisibility::Hidden);
        assert_eq!(
            book.defined_name("Local_x000D_B", 0).unwrap().sheet_scope,
            Some(0)
        );
    }
}

#[test]
fn workbook_rejects_duplicate_decoded_sheet_names_and_invalid_name_units() {
    use poirot::model::Workbook;
    use poirot_io::WorkbookReadError;

    let mut p = inventory();
    let workbook = p.parts.get_mut("documents/book.xml").unwrap();
    *workbook = String::from_utf8(workbook.clone())
        .unwrap()
        .replace(r#"name="Chart""#, r#"name="A_x000D_B""#)
        .replace(r#"name="Values""#, r#"name="A&#13;B""#)
        .into_bytes();
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes(p)),
        Err(IoError::Opc(OpcError::DuplicateIdentity { identity })) if identity == "A\rB"
    ));

    let invalid = |name| {
        let mut p = inventory();
        let workbook = p.parts.get_mut("documents/book.xml").unwrap();
        *workbook = String::from_utf8(workbook.clone())
            .unwrap()
            .replace(name, r#"name="A_xD800_B""#)
            .into_bytes();
        bytes(p)
    };
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&invalid(r#"name="Values""#)),
        Err(IoError::Opc(OpcError::InvalidSheetNameEncoding { name })) if name == "A_xD800_B"
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&invalid(r#"name="Same""#)),
        Err(IoError::Read(WorkbookReadError::InvalidDefinedNameEncoding { name })) if name == "A_xD800_B"
    ));
}

#[test]
fn workbook_admission_checks_xml_after_the_sheet_list_and_root() {
    let fixture = |tail: &str| {
        let mut p = inventory();
        p.parts
            .get_mut("documents/book.xml")
            .unwrap()
            .extend_from_slice(tail.as_bytes());
        bytes(p)
    };
    let allowed = fixture(" \t\r\n<!-- end of workbook --><?fixture end?><?π-2?>\n");
    let book = read_workbook_bytes::<poirot::model::Workbook>(&allowed).unwrap();
    assert_eq!(book.sheets()[0].name(), "Values");

    for tail in [
        "<sheet/>",
        "unknown",
        "&#x20;",
        "<![CDATA[ ]]>",
        "<??>",
        "<?XML?>",
        "<?123?>",
        "<?bad/name?>",
        "<?target \u{1}?>",
        "<!-- \u{1} -->",
    ] {
        assert!(matches!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(tail)),
            Err(IoError::Xml(XmlCodecError::UnexpectedWorkbookDocumentTail))
        ));
    }
    for tail in ["</workbook>", "<!-- truncated", "<!-- bad -- comment -->"] {
        assert!(matches!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(tail)),
            Err(IoError::Xml(XmlCodecError::Parse(_)))
        ));
    }
}

#[test]
fn invalid_target_resolution_never_repairs_escape_or_uri_syntax() {
    assert_eq!(
        resolve_target("documents/book.xml", "../data/cells.xml").unwrap(),
        "data/cells.xml"
    );
    for target in [
        "../../escape.xml",
        "https://host/sheet.xml",
        "a\\b",
        "a%2fb",
        "a#fragment",
        "a//b",
    ] {
        assert!(matches!(
            resolve_target("documents/book.xml", target),
            Err(OpcError::InvalidTarget { .. })
        ));
    }
}
#[test]
fn dangling_duplicate_wrong_namespace_and_external_required_relationships_fail_typed() {
    let mut p = inventory();
    p.parts.remove("data/cells.xml");
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::MissingPart {path})) if path == "data/cells.xml"
    ));
    let mut p = inventory();
    let rels = p.parts.get_mut("documents/_rels/book.xml.rels").unwrap();
    *rels = String::from_utf8(rels.clone())
        .unwrap()
        .replace("Id=\"chart\"", "Id=\"cells\"")
        .into_bytes();
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::DuplicateRelationship {path,id})) if path == "documents/_rels/book.xml.rels" && id == "cells"
    ));
    let mut p = inventory();
    let workbook = p.parts.get_mut("documents/book.xml").unwrap();
    *workbook = String::from_utf8(workbook.clone())
        .unwrap()
        .replace(
            "xmlns:links=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"",
            "xmlns:links=\"urn:wrong\"",
        )
        .into_bytes();
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::MissingSheetRelationship {name})) if name == "Chart"
    ));
    let mut p = inventory();
    let root = p.parts.get_mut("_rels/.rels").unwrap();
    *root = String::from_utf8(root.clone())
        .unwrap()
        .replace("Target=", "TargetMode=\"External\" Target=")
        .into_bytes();
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::ExternalRelationship {owner: None,id})) if id == "doc"
    ));
}

#[test]
fn invalid_local_scope_is_omitted_without_leaking_into_a_global_or_neighbor_name() {
    let mut p = inventory();
    let workbook = p.parts.get_mut("documents/book.xml").unwrap();
    *workbook = String::from_utf8(workbook.clone())
        .unwrap()
        .replace("localSheetId=\"1\"", "localSheetId=\"2\"")
        .into_bytes();
    let workbook = read_workbook_bytes::<poirot::model::Workbook>(&bytes(p)).unwrap();
    assert!(workbook.named_ranges.is_empty());
}

#[test]
fn missing_sheet_relationship_and_wrong_relationship_type_fail_during_planning() {
    let mut p = inventory();
    let workbook = p.parts.get_mut("documents/book.xml").unwrap();
    *workbook = String::from_utf8(workbook.clone())
        .unwrap()
        .replace("links:id=\"cells\"", "links:id=\"absent\"")
        .into_bytes();
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::MissingRelationship {id})) if id == "absent"
    ));
    let mut p = inventory();
    let rels = p.parts.get_mut("documents/_rels/book.xml.rels").unwrap();
    *rels = String::from_utf8(rels.clone())
        .unwrap()
        .replace("relationships/worksheet", "relationships/theme")
        .into_bytes();
    assert!(matches!(
        p.plan(),
        Err(IoError::Opc(OpcError::InvalidSheetRelationshipType {name,kind})) if name == "Values" && kind == "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme"
    ));
}

#[test]
fn external_link_policy_is_inspectable_and_executed_by_byte_adapter() {
    let mut p = inventory();
    let rels = p.parts.get_mut("documents/_rels/book.xml.rels").unwrap();
    *rels = String::from_utf8(rels.clone()).unwrap().replace("</Relationships>", "<Relationship Id=\"link\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink\" TargetMode=\"External\" Target=\"https://example.invalid/book.xlsx\"/></Relationships>").into_bytes();
    assert!(p.plan().unwrap().warnings.iter().any(|w| w.kind
        == poirot::model::ImportDiagnosticKind::ExternalLink
        && w.detail.contains("external relationship")));
    let policy = poirot::files::OpcImportPolicy {
        external_relationships: poirot::files::ExternalRelationshipPolicy::Reject,
    };
    assert!(matches!(
        p.plan_with_policy(policy),
        Err(IoError::Opc(OpcError::ExternalRelationship {owner: Some(owner),id})) if owner == "documents/book.xml" && id == "link"
    ));
    assert!(matches!(
        poirot::Workbook::load()
            .xlsx_policy(policy)
            .from_bytes(&bytes(p)),
        Err(IoError::Opc(OpcError::ExternalRelationship {owner: Some(owner),id})) if owner == "documents/book.xml" && id == "link"
    ));
}

#[test]
fn legal_percent_encoded_parts_use_raw_zip_names() {
    let p = inventory();
    let rename = |s: String| {
        s.replace("book.xml", "book%20name.xml")
            .replace("cells.xml", "cells%23%E2%82%AC.xml")
            .replace("custom.xml", "custom%25.xml")
    };
    let p = PackageInventory {
        parts: p
            .parts
            .into_iter()
            .map(|(path, xml)| {
                (
                    rename(path),
                    rename(String::from_utf8(xml).unwrap()).into_bytes(),
                )
            })
            .collect(),
    };
    let plan = p.plan().unwrap();
    assert_eq!(plan.workbook_part, "documents/book%20name.xml");
    assert_eq!(plan.sheets[1].part, "data/cells%23%E2%82%AC.xml");
    let report = read_workbook_bytes::<poirot::model::Workbook>(&bytes(p)).unwrap();
    let cell = report.sheets()[0].get("A1").unwrap();
    assert_eq!(cell.unwrap().value, poirot::model::CellValue::Number(17.0));
    assert_eq!(cell.unwrap().style.number_format.as_deref(), Some("0.000"));
    assert_eq!(report.named_ranges[0].sheet_scope, Some(0));
}

#[test]
fn encoded_uri_boundaries_are_checked_without_decoding_or_fallback() {
    for target in [
        "../data/a%20b.xml",
        "../data/a%23b.xml",
        "../data/%E2%82%AC.xml",
        "../data/a%25b.xml",
        "../data/a:b.xml",
    ] {
        assert_eq!(
            resolve_target("documents/book.xml", target).unwrap(),
            target.strip_prefix("../").unwrap()
        );
    }
    for target in [
        "a%",
        "a%2",
        "a%GG",
        "%2e%2e/escape.xml",
        "a%2Fb.xml",
        "a%5cb.xml",
        "a%41.xml",
        "../../escape%20name.xml",
        "//host/path.xml",
        "a//b.xml",
        "a/.../b.xml",
        "a/b./c.xml",
    ] {
        assert!(
            matches!(
                resolve_target("documents/book.xml", target),
                Err(OpcError::InvalidTarget { .. })
            ),
            "{target}"
        );
    }
    let mut p = inventory();
    let rels = p.parts.get_mut("documents/_rels/book.xml.rels").unwrap();
    *rels = String::from_utf8(rels.clone())
        .unwrap()
        .replace("cells.xml", "cells%20name.xml")
        .into_bytes();
    let cell_xml = p.parts.remove("data/cells.xml").unwrap();
    p.parts.insert("data/cells name.xml".into(), cell_xml);
    assert!(
        matches!(p.plan(), Err(IoError::Opc(OpcError::MissingPart {path})) if path == "data/cells%20name.xml")
    );
}

#[test]
fn identifier_plan_uses_shared_policy_and_preserves_raw_names() {
    let mut package = inventory();
    let xml = String::from_utf8(package.parts["documents/book.xml"].clone())
        .unwrap()
        .replace("name=\"Chart\"", "name=\"Ä\"")
        .replace("name=\"Values\"", "name=\"ä\"");
    package
        .parts
        .insert("documents/book.xml".into(), xml.into_bytes());
    assert!(matches!(
        package.plan(),
        Err(IoError::Opc(OpcError::DuplicateIdentity {identity})) if identity == "ä"
    ));
    let xml = String::from_utf8(package.parts["documents/book.xml"].clone())
        .unwrap()
        .replace("name=\"Ä\"", "name=\"Σ\"")
        .replace("name=\"ä\"", "name=\"σ\"");
    package
        .parts
        .insert("documents/book.xml".into(), xml.into_bytes());
    let plan = package.plan().unwrap();
    assert_eq!(plan.sheets[0].name, "Σ");
    assert_eq!(plan.sheets[1].name, "σ");
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.detail.contains("identifier comparison unsupported"))
    );
}

#[test]
fn empty_rows_and_cells_advance_implicit_coordinates_in_either_xml_form() {
    for (row, cell) in [("<row/>", "<c/>"), ("<row></row>", "<c></c>")] {
        let mut package = inventory();
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{row}<row>{cell}<c s="1"><v>17</v></c></row></sheetData></worksheet>"#
        );
        package
            .parts
            .insert("data/cells.xml".into(), xml.into_bytes());
        let workbook = read_workbook_bytes::<poirot::model::Workbook>(&bytes(package)).unwrap();
        let value = workbook.sheets()[0].get("B2").unwrap().unwrap();
        assert_eq!(value.value, poirot::model::CellValue::Number(17.0));
        assert_eq!(value.style.number_format.as_deref(), Some("0.000"));
    }
}
