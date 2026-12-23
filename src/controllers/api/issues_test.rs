use super::*;
#[test]
fn combines_repeated_and_comma_separated_select() {
    let selected = parse_select_fields(Some("select=id,summary&select%5B%5D=status&select=id"));
    let value = apply_select_projection(
        json!({"id":2,"status":10,"summary":"a","description":"b"}),
        selected.as_ref(),
    );
    assert_eq!(value, json!({"id":2,"status":10,"summary":"a"}));
    assert!(parse_select_fields(Some("select=,")).is_none());
}
