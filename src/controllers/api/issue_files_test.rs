use super::*;
#[test]
fn base64_vectors_and_invalid_padding() {
    for (raw, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(encode_base64(raw.as_bytes()), encoded);
        assert_eq!(decode_base64(encoded).unwrap(), raw.as_bytes());
    }
    for bad in ["Zg=", "====", "Z=AA", "Zg==Zg==", "AB=C", "!123"] {
        assert!(decode_base64(bad).is_err(), "{bad}");
    }
}
