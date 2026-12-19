use super::*;
#[test]
fn invalid_status_and_view_state_are_rejected() {
    let invalid = IdNameRef {
        id: Some(-1),
        name: None,
    };
    assert!(resolve_status(&invalid).is_err());
    assert!(resolve_view_state(&invalid).is_err());
    assert_eq!(
        resolve_status(&IdNameRef {
            id: Some(10),
            name: None
        })
        .unwrap(),
        10
    );
}
