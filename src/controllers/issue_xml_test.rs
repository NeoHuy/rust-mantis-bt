use super::*;
#[test]
fn php_export() {
    let doc = parse_mantis_xml(include_str!("../../tests/fixtures/mantis-2.28.4.xml")).unwrap();
    let issue = &doc.issues[0];
    assert_eq!(issue.children.notes[0].text, "Ghi chú & details");
    assert_eq!(issue.children.attachments[0].data, b"Hello");
    assert_eq!(issue.children.fields[0].value, "QA & Test");
}

#[test]
fn reject_bad_php_exports() {
    let xml = include_str!("../../tests/fixtures/mantis-2.28.4.xml");
    for bad in [
        xml.replace("SGVsbG8=", "AAAA"),
        xml.replace("sample.txt", "../sample.txt"),
        xml.replace("format=\"1\"", "format=\"2\""),
        xml.replace(
            "<mantis ",
            "<!DOCTYPE mantis [<!ENTITY sample 'text'>]><mantis ",
        ),
        xml.replace("Ghi chú", "&unknown;"),
    ] {
        assert!(parse_mantis_xml(&bad).is_err());
    }
}
