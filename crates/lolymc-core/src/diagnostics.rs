//! Local Minecraft log analysis. Text provided by a game or mod is untrusted.
//! The export is built from a vocabulary of known events, never from free text.
mod signatures;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level {
    Error,
    Warning,
    Info,
    Debug,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Issue {
    Java,
    Dependency,
    DamagedFile,
    Heap,
    NativeMemory,
}

/// Remove terminal formatting and omit credentials before displaying local lines.
/// This alone does not make a log suitable for sharing. See [Export].
pub fn local_line(line: &str) -> String {
    let mut result = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.next_if_eq(&'[').is_some() {
            chars.find(|c| ('@'..='~').contains(c));
        } else if (!c.is_control() || c == '\t')
            && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            result.push(c);
        }
    }
    let lower = result.to_ascii_lowercase();
    if [
        "accesstoken",
        "access_token",
        "access-token",
        "authorization",
        "bearer ",
        "--clientid",
        "--xuid",
        "refresh_token",
        "refreshtoken",
        "refresh-token",
        "sessionid",
        "session id",
        "--session",
        "token=",
        "token:",
        "api_key",
        "api-key",
        "apikey",
        "password",
        "passwd",
        "client_secret",
        "cookie:",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        return "[credentials omitted]".into();
    }
    if let Some((end, _)) = result.char_indices().nth(4096) {
        result.truncate(end);
    }
    result
}

#[derive(Debug)]
pub struct Line {
    pub level: Level,
    pub text: String,
    pub issue: Option<Issue>,
    normalized: String,
    event: &'static str,
}

#[derive(Debug, Default)]
pub struct Journal {
    pub lines: Vec<Line>,
}

fn declared_level(mut header: &str) -> Option<Level> {
    fn parse(name: &str) -> Option<Level> {
        match name {
            "error" | "fatal" => Some(Level::Error),
            "warn" | "warning" => Some(Level::Warning),
            "info" => Some(Level::Info),
            "debug" | "trace" => Some(Level::Debug),
            _ => None,
        }
    }
    if header.starts_with("<log4j:event ") {
        return parse(header.split_once("level=\"")?.1.split_once('"')?.0);
    }
    // Parse only header fields. Chat text like "[ERROR]" must never
    // change the severity of a preceding INFO event.
    if !header.starts_with('[') {
        return parse(header.split([' ', ':']).next()?);
    }
    for _ in 0..3 {
        let (tag, rest) = header.strip_prefix('[')?.split_once(']')?;
        if let Some(level) = parse(tag.rsplit('/').next()?) {
            return Some(level);
        }
        header = rest.trim_start();
    }
    None
}

impl Journal {
    pub fn parse<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut xml = None;
        let mut previous = Level::Info;
        let mut result = Self::default();
        for raw in lines {
            let text = local_line(raw);
            let normalized = text.to_lowercase();
            let lower = normalized.trim_start();
            let declared = declared_level(lower);
            if lower.starts_with("<log4j:event ") {
                xml = declared;
            }
            let trace = lower.starts_with("at ")
                || lower.starts_with("... ")
                || lower.starts_with("suppressed:");
            let (event, mut issue) = if lower.contains("[chat]") {
                ("[chat omitted]", None)
            } else {
                signatures::classify(lower)
            };
            let level = declared.or(xml).unwrap_or_else(|| {
                if trace {
                    previous
                } else if issue.is_some()
                    || lower.contains("exception:")
                    || lower.contains("error:")
                    || lower.starts_with("exception in thread ")
                    || lower.starts_with("caused by:")
                    || lower.starts_with("launch error")
                    || lower.starts_with("could not ")
                    || lower.starts_with("ошибка запуска")
                    || lower.starts_with("не удалось ")
                    || lower.starts_with("java exited with ")
                    || lower.starts_with("description:")
                    || lower.contains("fatal error has been detected")
                {
                    Level::Error
                } else {
                    Level::Info
                }
            });
            // Optional integrations can legitimately report missing classes in
            // DEBUG and WARN. Do not diagnose those as a failed launch.
            if level != Level::Error {
                issue = None;
            }
            if lower.contains("</log4j:event>") {
                xml = None;
            }
            previous = level;
            result.lines.push(Line {
                level,
                text,
                issue,
                normalized,
                event,
            });
        }
        result
    }

    /// Prefer a specific cause over a wrapper exception or the JVM exit status.
    /// Without a signature still give the original error to the local viewer.
    pub fn diagnostic(&self) -> Option<(usize, &Line)> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.level == Level::Error)
            .max_by_key(|(_, l)| match l.issue {
                Some(Issue::Dependency) => 3,
                Some(_) => 4,
                None if l.normalized.trim_start().starts_with("caused by:") => 2,
                None if l.normalized.trim_start().starts_with("at ")
                    || l.normalized.trim_start().starts_with("... ")
                    || l.normalized.trim_start().starts_with('<') =>
                {
                    0
                }
                None => 1,
            })
    }

    pub fn select(&self, query: &str, level: Option<Level>) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                level.is_none_or(|v| line.level == v) && line.normalized.contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Include only fixed labels, line numbers and severity. Mods may print
    /// arbitrary personal data, even in exception messages or stack frames.
    pub fn export(&self, indices: &[usize]) -> Export {
        use std::fmt::Write as _;
        let mut text = String::new();
        for &index in indices {
            if let Some(line) = self.lines.get(index) {
                writeln!(
                    text,
                    "{:>5}  {:<5}  {}",
                    index + 1,
                    line.level.label(),
                    line.event
                )
                .expect("formatting into a String cannot fail");
            }
        }
        Export(text)
    }
}

/// A reviewed log is the only type accepted by the runtime export writer.
#[derive(Debug)]
pub struct Export(String);

impl Export {
    pub fn text(&self) -> &str {
        &self.0
    }
}
