use lolymc_runtime::{hash, read};
use std::path::Path;
#[test]
fn offline_verifies_cached_bytes() {
    let path = Path::new("../../tests/fixtures/vanilla.json");
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(read(None, "", path, Some(&hash(&bytes))).unwrap(), bytes);
    assert!(read(None, "", path, Some(&"0".repeat(40))).is_err());
}
#[test]
fn invalid_digest_rejected_before_io() {
    assert!(
        read(None, "", Path::new("missing"), Some("../test"))
            .unwrap_err()
            .to_string()
            .contains("SHA1")
    );
}
