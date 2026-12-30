//! Both Fabric-style predicates and Maven intervals can occur in a single library.
//! Unsupported conventions are inconclusive, never a definitive incompatibility.
use super::Requirement;
use semver::{Version, VersionReq};
use std::cmp::Ordering;

pub(super) fn any(values: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut result = Some(false);
    for value in values {
        match value {
            Some(true) => return Some(true),
            None => result = None,
            _ => {}
        }
    }
    result
}
fn all(values: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut result = Some(true);
    for value in values {
        match value {
            Some(false) => return Some(false),
            None => result = None,
            _ => {}
        }
    }
    result
}
impl Requirement {
    /// None means the version or syntax isn't precise enough for an automatic verdict.
    pub fn satisfied(&self, version: Option<&str>) -> Option<bool> {
        match self {
            Self::Any => Some(true),
            Self::Unknown => None,
            Self::Range(value) => matches(value.trim(), version?),
            Self::OneOf(items) => any(items.iter().map(|r| r.satisfied(version))),
            Self::All(items) => all(items.iter().map(|r| r.satisfied(version))),
        }
    }
}

fn numeric(raw: &str) -> Option<Version> {
    let raw = raw.strip_prefix('v').unwrap_or(raw);
    let pos = raw.find(['-', '+']).unwrap_or(raw.len());
    let (main, suffix) = raw.split_at(pos);
    if !main.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let padding = match main.matches('.').count() {
        0 => ".0.0",
        1 => ".0",
        2 => "",
        _ => return None,
    };
    Version::parse(&format!("{main}{padding}{suffix}")).ok()
}

fn compare(actual: &str, wanted: &str) -> Option<Ordering> {
    if actual == wanted {
        return Some(Ordering::Equal);
    }
    Some(numeric(actual)?.cmp_precedence(&numeric(wanted)?))
}

fn maven(range: &str, actual: &str) -> Option<bool> {
    let mut rest = range;
    let mut ranges = vec![];
    while !rest.is_empty() {
        let end = rest.find([')', ']'])?;
        let (current, more) = rest.split_at(end + 1);
        let include_lo = match current.as_bytes().first()? {
            b'[' => true,
            b'(' => false,
            _ => return None,
        };
        let include_hi = current.ends_with(']');
        let body = current.get(1..end)?.trim();
        ranges.push(if let Some((lo, hi)) = body.split_once(',') {
            let lo = lo.trim();
            let hi = hi.trim();
            let left = if lo.is_empty() {
                Some(true)
            } else {
                compare(actual, lo).map(|cmp| cmp.is_gt() || include_lo && cmp.is_eq())
            };
            let right = if hi.is_empty() {
                Some(true)
            } else {
                compare(actual, hi).map(|cmp| cmp.is_lt() || include_hi && cmp.is_eq())
            };
            all([left, right])
        } else if include_lo && include_hi {
            compare(actual, body).map(Ordering::is_eq)
        } else {
            None
        });
        if more.trim().is_empty() {
            break;
        }
        rest = more.trim().strip_prefix(',')?.trim();
    }
    any(ranges)
}

fn predicate(value: &str, actual: &str) -> Option<bool> {
    if matches!(value, "*" | "x" | "X") {
        return Some(true);
    }
    if value.starts_with(['^', '~']) {
        return Some(VersionReq::parse(value).ok()?.matches(&numeric(actual)?));
    }
    for op in [">=", "<=", "!=", ">", "<", "="] {
        if let Some(target) = value.strip_prefix(op) {
            let cmp = compare(actual, target.trim())?;
            return Some(match op {
                ">=" => cmp.is_ge(),
                "<=" => cmp.is_le(),
                ">" => cmp.is_gt(),
                "<" => cmp.is_lt(),
                "!=" => cmp.is_ne(),
                _ => cmp.is_eq(),
            });
        }
    }
    if value.split('.').any(|p| matches!(p, "x" | "X" | "*")) {
        let version = numeric(actual)?;
        for (index, token) in value.split('.').enumerate() {
            if matches!(token, "x" | "X" | "*") {
                continue;
            }
            if [version.major, version.minor, version.patch].get(index)?
                != &token.parse::<u64>().ok()?
            {
                return Some(false);
            }
        }
        return Some(true);
    }
    compare(actual, value).map(Ordering::is_eq)
}

fn matches(value: &str, actual: &str) -> Option<bool> {
    if value.is_empty() {
        return None;
    }
    if value.starts_with(['[', '(']) {
        return maven(value, actual);
    }
    any(value.split("||").map(|group| {
        let normalized = group.replace(',', " ");
        let mut tokens = normalized.split_whitespace();
        let mut conditions = vec![];
        while let Some(token) = tokens.next() {
            conditions.push(
                if matches!(token, "<" | ">" | ">=" | "<=" | "=" | "!=" | "^" | "~") {
                    predicate(&format!("{token}{}", tokens.next()?), actual)
                } else {
                    predicate(token, actual)
                },
            )
        }
        if conditions.is_empty() {
            None
        } else {
            all(conditions)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_fabric_and_maven_ranges_without_guessing_release_names() {
        for value in [
            "1.21.x",
            ">=1.20.1 <1.22",
            "~1.21.0",
            "^1.20.1",
            ">= 1.21, <= 1.21.1",
            "[1.21.1,1.22)",
            "[1.21.1]",
            "(,1.20],[1.21,)",
            "1.20.2 || 1.21.1",
        ] {
            assert_eq!(matches(value, "1.21.1"), Some(true), "{value}");
        }
        for value in [
            "1.20.x",
            "~1.21.2",
            "[1.18,1.21.1)",
            "(1.21.1,)",
            "[1.20.1]",
            "1.20.1 || 1.22.1",
        ] {
            assert_eq!(matches(value, "1.21.1"), Some(false), "{value}");
        }
        assert_eq!(matches("[1.21,1.22)", "24w20a"), None);
        assert_eq!(matches("*", "dev"), Some(true));
        assert_eq!(matches("2026-beta-1", "2026-beta-1"), Some(true));
        assert_eq!(matches(">=0.15.0", "0.15.0+build.9"), Some(true));
        assert_eq!(matches(">0.15.0", "0.15.0-rc.2"), Some(false));
        assert_eq!(matches("[1", "1.21.1"), None);
    }
}
