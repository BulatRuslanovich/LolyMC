use lolymc_core::{assess, minecraft::Target};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/vanilla.json")).unwrap()
}
#[test]
fn legacy_is_explicitly_rejected() {
    let d = json!({"minecraftArguments":"--username test"});
    assert_eq!(assess(&d).format, "legacy");
    assert!(Target::LinuxX64.preview(&d).unwrap_err().contains("legacy"));
}
#[test]
fn missing_arguments_are_not_treated_as_legacy() {
    assert_eq!(assess(&json!({})).format, "unknown");
    assert!(Target::WindowsX64.preview(&json!({})).is_err());
}
#[test]
fn native_and_rule_order() {
    let p = Target::LinuxX64.preview(&fixture()).unwrap();
    assert_eq!(p.classpath, ["common.jar", "versions/fixture/fixture.jar"]);
    assert_eq!(p.extract, ["linux.jar"]);
    assert_eq!(p.jvm, ["-cp", "${classpath}"]);
    assert_eq!(p.game, ["--gameDir", "${game_directory}"]);
}
#[test]
fn multiple_arguments_retain_spaces() {
    let p = Target::WindowsX64.preview(&fixture()).unwrap();
    assert!(p.extract.is_empty());
    assert_eq!(p.classpath[1], "win.jar");
    assert_eq!(p.jvm[2], "-Dos.name=Windows 10");
    assert_eq!(p.jvm.len(), 4);
}
#[test]
fn missing_native_is_reported() {
    let mut d = fixture();
    d["libraries"][0]["downloads"]["classifiers"] = json!({});
    assert!(Target::LinuxX64.preview(&d).is_err());
}
#[test]
fn invalid_rule_is_rejected() {
    let mut d = fixture();
    d["libraries"][1]["rules"][0]["action"] = json!("skip");
    assert!(Target::LinuxX64.preview(&d).is_err());
}
