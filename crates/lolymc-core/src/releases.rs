//! Accept stable versions only. No URLs, commands or asset paths leave the parser.
use semver::Version;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Unpublished,
    Current,
    Available(String),
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

pub fn compare(installed: &str, body: &[u8]) -> Result<Update, &'static str> {
    let release: Release = serde_json::from_slice(body).map_err(|_| "Invalid release metadata")?;
    let tag = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let version = Version::parse(tag).map_err(|_| "Invalid release version")?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Err("Expected a stable release");
    }
    let current = Version::parse(installed).map_err(|_| "Invalid launcher version")?;
    Ok(if version.cmp_precedence(&current).is_gt() {
        Update::Available(version.to_string())
    } else {
        Update::Current
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_announces_new_stable_versions() {
        let response = |tag: &str, draft: bool, pre: bool| {
            serde_json::to_vec(&serde_json::json!({
                "tag_name":tag, "draft":draft,"prerelease":pre,"html_url":"file:///ignored"
            }))
            .unwrap()
        };
        let latest = response("v0.0.10", false, false);
        for installed in ["0.0.9", "0.0.10-dev"] {
            assert_eq!(
                compare(installed, &latest),
                Ok(Update::Available("0.0.10".into()))
            );
        }
        for installed in ["0.0.10", "1.0.0"] {
            assert_eq!(compare(installed, &latest), Ok(Update::Current));
        }
        for input in [
            response("1.0.0", true, false),
            response("1.0.0", false, true),
            response("1.0.0-beta", false, false),
            response("v1/file", false, false),
            vec![],
        ] {
            assert!(compare("0.0.1", &input).is_err());
        }
    }
}
