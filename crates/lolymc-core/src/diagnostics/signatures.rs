use super::Issue::{self, *};

// Canonical text doubles as the safe event label for the export. A diagnosis
// is a hint, not a reason to run a repair or change the launch configuration.
pub(super) fn classify(line: &str) -> (&'static str, Option<Issue>) {
    let has = |parts: &[&str]| parts.iter().any(|part| line.contains(part));
    if has(&[
        "could not reserve enough space",
        "native memory allocation",
        "cannot allocate memory",
        "there is insufficient memory",
        "failed to map memory",
        "unable to create native thread",
        "direct buffer memory",
        "invalid maximum heap size",
        "initial heap size set to a larger value",
    ]) {
        ("JVM memory allocation failed", Some(NativeMemory))
    } else if has(&[
        "outofmemoryerror",
        "java heap space",
        "gc overhead limit exceeded",
        "out of memory",
        "outofmemoryexception",
    ]) {
        ("OutOfMemoryError", Some(Heap))
    } else if has(&[
        "unsupportedclassversionerror",
        "more recent version of the java runtime",
        "unsupported class file major version",
        "unsupported major.minor version",
    ]) {
        ("UnsupportedClassVersionError", Some(Java))
    } else if has(&[
        "expected java ",
        "expected x86-64 jvm",
        "java not found",
        "expected a java executable",
        "java version check timed out",
        "java probe exited",
        "requires java ",
        "requires any version of java",
    ]) || line.contains("requires version") && has(&[" of java", "(java)", " of 'java'"])
        || line.contains("java ") && line.contains(" x64 not found")
    {
        ("Java requirement not met", Some(Java))
    } else if has(&[
        "zipexception",
        "invalid or corrupt jarfile",
        "zip end header not found",
        "invalid cen header",
        "invalid loc header",
        "error in opening zip file",
        "archive is corrupt",
    ]) {
        ("Corrupt JAR or ZIP", Some(DamagedFile))
    } else if has(&[
        "checksum mismatch",
        "hash mismatch",
        "missing or corrupt",
        "missing or damaged processor output",
        "invalid size or checksum",
        "invalid installed library",
        "invalid cached version",
        "invalid loader installation",
        "invalid loader profile",
    ]) {
        ("Missing or corrupt file", Some(DamagedFile))
    } else if line.contains("noclassdeffounderror") && !line.contains("could not initialize class")
    {
        ("NoClassDefFoundError", Some(Dependency))
    } else if line.contains("classnotfoundexception") {
        ("ClassNotFoundException", Some(Dependency))
    } else if has(&[
        "missing mandatory dependencies",
        "missing or unsupported mandatory dependencies",
        "missing required mod",
        "missing dependencies",
        "incompatible mod set",
        "incompatible mods found",
        "requires a mod",
        "missing maven dependency",
        "missingmodsexception",
    ]) || line.contains("requires ")
        && has(&[
            "which is missing",
            "is not installed",
            "but only the wrong version",
            "currently, ",
            "is missing!",
        ])
    {
        ("Missing or incompatible mod dependency", Some(Dependency))
    } else {
        let event = [
            ("nullpointerexception", "NullPointerException"),
            ("illegalargumentexception", "IllegalArgumentException"),
            ("illegalstateexception", "IllegalStateException"),
            ("runtimeexception", "RuntimeException"),
            ("nosuchmethoderror", "NoSuchMethodError"),
            ("nosuchfielderror", "NoSuchFieldError"),
            ("mixinapplyerror", "MixinApplyError"),
            ("mixintransformererror", "MixinTransformerError"),
            ("unsatisfiedlinkerror", "UnsatisfiedLinkError"),
            ("unknownhostexception", "UnknownHostException"),
            ("connectexception", "ConnectException"),
            ("sockettimeoutexception", "SocketTimeoutException"),
            ("filenotfoundexception", "FileNotFoundException"),
            ("accessdeniedexception", "AccessDeniedException"),
            ("ioexception", "IOException"),
            ("glfw error", "GLFW error"),
            ("fatal error has been detected", "JVM fatal error"),
            ("minecraft crash report", "Minecraft crash report"),
            ("crash report saved", "Crash report saved"),
            ("file checks passed", "File checks passed"),
            ("java exited with", "JVM exited unsuccessfully"),
            ("launch error", "Launch failed"),
            ("game closed", "Game exited"),
            ("ошибка запуска", "Launch failed"),
            ("игра завершена", "Game exited"),
            ("stopping!", "Stopping game"),
            ("[credentials omitted]", "[credentials omitted]"),
        ]
        .into_iter()
        .find(|(pat, _)| line.contains(pat))
        .map(|(_, label)| label)
        .unwrap_or(if line.starts_with("at ") {
            "[stack frame]"
        } else {
            "[message omitted]"
        });
        (event, None)
    }
}
