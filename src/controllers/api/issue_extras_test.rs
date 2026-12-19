use super::*;
#[test]
fn tag_payload_accepts_named_and_batch_inputs() {
    let batch: RestAttachTagsPayload =
        serde_json::from_str(r#"{"tags":["first",{"id":3}]}"#).unwrap();
    assert!(matches!(batch,RestAttachTagsPayload::Many {tags} if tags.len()==2));
    assert!(serde_json::from_str::<RestAttachTagsPayload>("false").is_err());
}
