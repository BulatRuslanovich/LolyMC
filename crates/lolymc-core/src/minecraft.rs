//! Vanilla launch preview. No filesystem access and no execution of manifest content.
use serde::Serialize;
use serde_json::Value;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    WindowsX64,
    LinuxX64,
}

#[derive(Serialize, Debug)]
pub struct Preview {
    pub java_major: u64,
    pub main_class: String,
    pub classpath: Vec<String>,
    pub extract: Vec<String>,
    pub jvm: Vec<String>,
    pub game: Vec<String>,
}

impl Target {
    fn os(self) -> &'static str {
        match self {
            Self::WindowsX64 => "windows",
            Self::LinuxX64 => "linux",
        }
    }
    // Evaluate in declaration order. Optional features are disabled for the preview.
    fn allows(self, item: &Value) -> Result<bool> {
        let Some(rules) = item.get("rules") else {
            return Ok(true);
        };
        let mut enabled = false;
        for rule in rules.as_array().ok_or("invalid rules")? {
            let os = &rule["os"];
            if os["name"].as_str().is_some_and(|s| s != self.os()) {
                continue;
            }
            if let Some(arch) = os["arch"].as_str()
                && !matches!(arch, "amd64" | "x86_64")
            {
                continue;
            }
            if let Some(version) = os["version"].as_str()
                && !(self == Self::WindowsX64 && version == r"^10\.")
            {
                return Err("unknown OS version rule");
            }
            if let Some(features) = rule["features"].as_object()
                && features.values().any(|v| v != false)
            {
                continue;
            }
            enabled = match rule["action"].as_str() {
                Some("allow") => true,
                Some("disallow") => false,
                _ => return Err("invalid rule action"),
            };
        }
        Ok(enabled)
    }
    fn arguments(self, args: &Value) -> Result<Vec<String>> {
        let mut result = Vec::new();
        for arg in args.as_array().ok_or("invalid arguments")? {
            if !self.allows(arg)? {
                continue;
            }
            let value = arg.get("value").unwrap_or(arg);
            for element in value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(value))
            {
                result.push(element.as_str().ok_or("invalid argument")?.to_owned());
            }
        }
        Ok(result)
    }
    pub fn preview(self, doc: &Value) -> Result<Preview> {
        let assessment = crate::assess(doc);
        if let Some(reason) = assessment.reason {
            return Err(reason);
        }
        let mut classpath = Vec::new();
        let mut extract = Vec::new();
        for lib in doc["libraries"].as_array().ok_or("missing libraries")? {
            if !self.allows(lib)? {
                continue;
            }
            let downloads = &lib["downloads"];
            if let Some(artifact) = downloads.get("artifact") {
                classpath.push(
                    artifact["path"]
                        .as_str()
                        .ok_or("missing library path")?
                        .to_owned(),
                );
            } else if lib.get("natives").is_none() {
                return Err("missing library artifact");
            }
            if let Some(name) = lib["natives"][self.os()].as_str() {
                let key = name.replace("${arch}", "64");
                extract.push(
                    downloads["classifiers"][key]["path"]
                        .as_str()
                        .ok_or("missing native library")?
                        .to_owned(),
                );
            }
        }
        classpath.push(format!(
            "versions/{0}/{0}.jar",
            doc["id"].as_str().ok_or("missing version id")?
        ));
        Ok(Preview {
            java_major: assessment.java.ok_or("missing Java version")?,
            main_class: doc["mainClass"]
                .as_str()
                .ok_or("missing main class")?
                .to_owned(),
            classpath,
            extract,
            jvm: self.arguments(&doc["arguments"]["jvm"])?,
            game: self.arguments(&doc["arguments"]["game"])?,
        })
    }
}
