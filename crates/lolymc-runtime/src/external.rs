//! Open a user-selected folder, image or known provider page in the system handler.
use crate::{Result, downloads::is_link};
use std::path::Path;
use url::Url;

pub fn open_path(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)?;
    let meta = path.symlink_metadata()?;
    if is_link(&meta)
        || !(meta.is_dir()
            || (meta.is_file()
                && path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|ext| {
                        matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg")
                    })))
    {
        return Err("select a regular image or a directory".into());
    }
    open::that_detached(path)?;
    Ok(())
}

pub fn provider_url(url: &str) -> Result<Url> {
    let parsed = Url::parse(url)?;
    if parsed.scheme() != "https"
        || !matches!(
            parsed.host_str(),
            Some("curseforge.com" | "www.curseforge.com" | "modrinth.com" | "www.modrinth.com")
        )
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || url.chars().any(char::is_control)
    {
        return Err("unsupported provider page".into());
    }
    Ok(parsed)
}

pub fn open_url(url: &str) -> Result<()> {
    open::that_detached(provider_url(url)?.as_str())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_provider_pages_may_open_from_metadata() {
        for value in [
            "file:///tmp/x",
            "javascript:alert()",
            "https://modrinth.com@other.org/x",
            "https://www.curseforge.com.example/x",
            "https://modrinth.com:8443/mod",
        ] {
            assert!(super::provider_url(value).is_err());
        }
        assert!(super::provider_url("https://www.curseforge.com/minecraft/mc-mods").is_ok());
    }
}
