use lolymc_core::diagnostics::{Issue, Journal, Level, local_line};

#[test]
fn recognizes_launcher_and_game_failures_without_treating_warnings_as_crashes() {
    for (message, issue) in [
        ("Ошибка запуска — expected Java 21, found 17", Issue::Java),
        ("Java 17 x64 not found", Issue::Java),
        (
            "java.lang.UnsupportedClassVersionError: expected 61",
            Issue::Java,
        ),
        (
            "Mod 'Base' requires version 21 or later of 'OpenJDK' (java), but only the wrong version is present!",
            Issue::Java,
        ),
        (
            "[main/ERROR] Missing or unsupported mandatory dependencies:",
            Issue::Dependency,
        ),
        (
            "Mod 'alpha' requires version 2 of beta, which is missing!",
            Issue::Dependency,
        ),
        (
            "Caused by: java.lang.NoClassDefFoundError: example/Util",
            Issue::Dependency,
        ),
        (
            "assets/indexes/17.json: missing or corrupt",
            Issue::DamagedFile,
        ),
        (
            "Processor output checksum mismatch at foo.jar",
            Issue::DamagedFile,
        ),
        (
            "java.util.zip.ZipException: invalid LOC header",
            Issue::DamagedFile,
        ),
        (
            "Exception in thread \"main\" java.lang.OutOfMemoryError: Java heap space",
            Issue::Heap,
        ),
        (
            "Could not reserve enough space for 2097152KB object heap",
            Issue::NativeMemory,
        ),
        (
            "java.lang.OutOfMemoryError: unable to create native thread",
            Issue::NativeMemory,
        ),
    ] {
        let journal = Journal::parse([message, "Ошибка запуска — Java exited with exit status: 1"]);
        let (n, diagnostic) = journal.diagnostic().unwrap();
        assert_eq!((n, diagnostic.issue), (0, Some(issue)), "{message}");
    }
    let benign = Journal::parse([
        "[WARN] Optional integration skipped: ClassNotFoundException",
        "[Render thread/INFO]: [CHAT] [ERROR] OutOfMemoryError",
        "[main/INFO] Starting game",
    ]);
    assert!(benign.diagnostic().is_none());
}

#[test]
fn xml_event_and_stack_frames_keep_severity_and_search_ignores_case() {
    let journal = Journal::parse([
        r#"<log4j:Event logger="Main" level="WARN" thread="main">"#,
        "   <log4j:Message><![CDATA[Тест]]></log4j:Message>",
        "</log4j:Event>",
        "[00:42:11] [main/INFO]: ТЕСТ",
        "Caused by: com.example.StrangeException: не вышло",
        "\tat com.example.Main.foo(Main.java:1)",
        "[main/DEBUG] result",
    ]);
    assert_eq!(journal.select("тЕст", None), [1, 3]);
    assert_eq!(journal.select("тест", Some(Level::Warning)), [1]);
    assert_eq!(journal.select("", Some(Level::Error)), [4, 5]);
    assert_eq!(journal.select("", Some(Level::Debug)), [6]);
    let (n, diagnostic) = journal.diagnostic().unwrap();
    assert_eq!(n, 4);
    assert_eq!(diagnostic.issue, None);
    assert_eq!(
        diagnostic.text,
        "Caused by: com.example.StrangeException: не вышло"
    );
}

#[test]
fn export_never_uses_free_text_or_user_supplied_filters() {
    let journal = Journal::parse([
        r#"[main/ERROR] java.lang.NullPointerException: C:\Users\Ольга\%Private% @192.168.10.11:25565"#,
        "   at me.Private.Main.main(Main.java:21)",
        "Authorization: Bearer abc",
        "[main/INFO]: [CHAT] <Private> secret",
        "nick Private, /home/Private, 8627dd98-e6be-3c21-b8a8-e92344183641, https://example.net/?id=t, test@mail.test",
        "java.lang.OutOfMemoryError: Private",
    ]);
    assert_eq!(journal.lines[2].text, "[credentials omitted]");
    let report = journal.export(&journal.select("Private", Some(Level::Error)));
    assert_eq!(
        report.text(),
        "    1  ERROR  NullPointerException\n    2  ERROR  [stack frame]\n    6  ERROR  OutOfMemoryError\n"
    );
    let full = journal.export(&journal.select("", None));
    for raw in [
        "Private",
        "Ольга",
        "192.",
        "secret",
        "abc",
        "8627",
        ".net",
        "mail.test",
    ] {
        assert!(!full.text().contains(raw));
    }
}

#[test]
fn local_display_bounds_lines_and_strips_control_sequences_before_redaction() {
    assert_eq!(local_line("\u{1b}[31mHi\u{1b}[0m\r\n"), "Hi");
    assert_eq!(local_line("A\u{202e}BC"), "ABC");
    assert_eq!(local_line(&"я".repeat(5000)).chars().count(), 4096);
    for command in [
        "--accessToken SECRET",
        "Api-Key: SECRET",
        "--refresh_token SECRET",
        "aut\x1b[34mhorization: SECRET",
        "cookie: SECRET",
        "password=SECRET",
    ] {
        assert_eq!(local_line(command), "[credentials omitted]");
    }
}
