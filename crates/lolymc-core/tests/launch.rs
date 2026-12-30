use lolymc_core::{
    launch::{Settings, offline_id, safe_relative},
    minecraft::Target,
};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/vanilla.json")).unwrap()
}
fn settings() -> Settings<'static> {
    Settings {
        root: "C:/Игры Minecraft",
        java: "java",
        name: "Steve",
        natives: "C:/Temp/native",
    }
}
#[test]
fn profile_matches_java() {
    assert_eq!(
        offline_id("Steve").unwrap(),
        "5627dd98e6be3c21b8a8e92344183641"
    );
    for name in ["", "two words", "12345678901234567", "--version"] {
        assert!(offline_id(name).is_err());
    }
}
#[test]
fn preserves_argument_boundaries() {
    let p = Target::WindowsX64
        .launch_plan(&fixture(), settings())
        .unwrap();
    assert_eq!(p.game, ["--gameDir", "C:/Игры Minecraft/instances/fixture"]);
    assert_eq!(p.jvm[1], p.classpath.join(";"));
    assert_eq!(
        p.classpath[2],
        "C:/Игры Minecraft/versions/fixture/fixture.jar"
    );
}
#[test]
fn rejects_unsafe_paths() {
    for k in [
        "../bad",
        "/etc",
        "some/../file",
        "a\\..\\b",
        "C:evil",
        "a//b",
        "aux.json",
        "lpt1",
        "PRN",
        ".",
        "COM2.bin",
        "nul",
        "folder/invalid*",
    ] {
        assert!(!safe_relative(k));
    }
    let mut d = fixture();
    d["id"] = json!("../../escape");
    assert!(Target::WindowsX64.launch_plan(&d, settings()).is_err());
}
#[test]
fn two_instances_share_files_but_do_not_share_worlds() {
    let options = |id| lolymc_core::launch::LaunchOptions {
        instance: Some(id),
        memory_mib: Some(4096),
        extra_jvm: &[],
        asset_index: None,
    };
    let first = Target::WindowsX64
        .launch_for(&fixture(), settings(), options("one"))
        .unwrap();
    let second = Target::WindowsX64
        .launch_for(&fixture(), settings(), options("two"))
        .unwrap();
    assert_eq!(first.classpath, second.classpath);
    assert_ne!(first.working_dir, second.working_dir);
    assert_eq!(first.jvm[0], "-Xmx4096M");
    assert_eq!(first.game[1], first.working_dir);
    assert!(
        Target::WindowsX64
            .launch_for(&fixture(), settings(), options("../escape"))
            .is_err()
    );
}
#[test]
fn unknown_variable_fails_closed() {
    let mut d = fixture();
    d["arguments"]["game"] = json!(["${new_variable}"]);
    assert!(Target::WindowsX64.launch_plan(&d, settings()).is_err());
}
#[test]
fn expansion_is_not_recursive() {
    let p = Target::LinuxX64
        .launch_plan(
            &fixture(),
            Settings {
                root: "/home/${game_directory}",
                ..settings()
            },
        )
        .unwrap();
    assert_eq!(p.jvm[1], p.classpath.join(":"));
    assert_eq!(p.game[1], "/home/${game_directory}/instances/fixture");
}
