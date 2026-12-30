//! Format and path policy for importing client packs. This module never opens archives.
use crate::{
    install::Checksum,
    instances::{Entry, valid_id, validate_memory},
    launch::safe_relative,
    loader::{Kind, Loader, valid_token},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

pub const MAX_ENTRIES: usize = 60_000;
pub const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 32 * 1024 * 1024 * 1024;
pub const MAX_INDEX: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Modrinth,
    CurseForge,
    MultiMc,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Modrinth => "Modrinth",
            Self::CurseForge => "CurseForge",
            Self::MultiMc => "PolyMC / Prism Launcher",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Description {
    pub format: Format,
    pub name: String,
    pub game: String,
    pub release: Option<String>,
    pub loader: Option<Loader>,
    pub memory_mib: Option<u32>,
    pub cover_key: Option<String>,
    pub notes: Vec<String>,
    pub unsupported_components: Vec<String>,
    pub files: Vec<Remote>,
    pub overrides: String,
}

impl Description {
    fn new(format: Format, name: &str, game: &str, loader: Option<Loader>) -> Result<Self> {
        if !valid_id(game) {
            return Err("Некорректная версия Minecraft в описании сборки".into());
        }
        if let Some(loader) = &loader {
            loader.validate(game)?;
        }
        let name = clean_name(name);
        let mut notes = Vec::new();
        if legacy(game) {
            notes.push("Старая версия Minecraft. Можно отдельно сохранить миры и скриншоты. При открытии в новой версии мир может измениться необратимо.".to_owned());
        }
        Ok(Self {
            format,
            name,
            game: game.into(),
            release: None,
            loader,
            memory_mib: None,
            cover_key: None,
            notes,
            unsupported_components: Vec::new(),
            files: Vec::new(),
            overrides: "overrides".into(),
        })
    }

    pub fn entry(&self, id: String, name: &str) -> Result<Entry> {
        if legacy(&self.game) {
            return Err("Для старых версий доступен только экспорт пользовательских данных".into());
        }
        let mut entry = Entry::new(id, name.trim().to_owned(), self.game.clone());
        entry.loader = self.loader.clone();
        entry.overrides.memory_mib = self.memory_mib;
        entry.validate()?;
        Ok(entry)
    }
}

pub fn clean_name(raw: &str) -> String {
    let name: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if name.trim().is_empty() {
        "Импортированная сборка".into()
    } else {
        name
    }
}

pub fn distinct_name<'a>(name: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let names: BTreeSet<_> = taken.into_iter().map(str::to_lowercase).collect();
    let base = clean_name(name);
    if !names.contains(&base.to_lowercase()) {
        return base;
    }
    for n in 2u64.. {
        let suffix = format!(" ({n})");
        let candidate = format!(
            "{}{}",
            base.chars()
                .take(80 - suffix.len())
                .collect::<String>()
                .trim_end(),
            suffix
        );
        if !names.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

/// A conservative filter for known legacy formats. The launcher checks the real manifest later.
pub fn legacy(game: &str) -> bool {
    let mut split = game.split('.');
    let major = split.next().unwrap_or_default();
    if major == "1"
        && let Some(minor) = split.next()
    {
        let digits: String = minor.chars().take_while(char::is_ascii_digit).collect();
        return digits.parse::<u32>().is_ok_and(|v| v < 13);
    }
    if let Some((year, _)) = game.split_once('w')
        && year.len() == 2
        && year.parse::<u8>().is_ok_and(|v| v < 17)
    {
        return true;
    }
    ["a", "b", "c", "inf-", "rd-"]
        .iter()
        .any(|prefix| game.starts_with(prefix))
}

#[derive(Debug, Clone)]
pub struct Remote {
    pub required: bool,
    pub source: Source,
}
#[derive(Debug, Clone)]
pub enum Source {
    Modrinth(ModrinthFile),
    CurseForge(CurseFile),
}

impl Remote {
    pub fn label(&self) -> String {
        match &self.source {
            Source::Modrinth(m) => m.path.clone(),
            Source::CurseForge(c) => format!(
                "Проект {}   ·   файл {}{}",
                c.project,
                c.file,
                c.name
                    .as_ref()
                    .map(|n| format!("   ·   {n}"))
                    .unwrap_or_default()
            ),
        }
    }
    pub fn size(&self) -> Option<u64> {
        match &self.source {
            Source::Modrinth(m) => Some(m.file_size),
            Source::CurseForge(c) => c.size,
        }
    }
    /// Only match a directory entry automatically when the package pins its
    /// contents. A CurseForge project/file ID alone cannot identify a local JAR.
    pub fn verified_name(&self) -> Option<&str> {
        match &self.source {
            Source::Modrinth(m) => m.path.rsplit('/').next(),
            Source::CurseForge(c) if c.sha1.is_some() || c.md5.is_some() => c.name.as_deref(),
            Source::CurseForge(_) => None,
        }
    }
    pub fn expected(&self) -> Vec<Checksum> {
        match &self.source {
            Source::Modrinth(m) => vec![
                Checksum::Sha512(m.hashes.sha512.clone()),
                Checksum::Sha1(m.hashes.sha1.clone()),
            ],
            Source::CurseForge(c) => c.sha1.clone().map(Checksum::Sha1).into_iter().collect(),
        }
    }
    pub fn author_page(&self) -> Option<String> {
        match &self.source {
            Source::CurseForge(c) => Some(format!(
                "https://www.curseforge.com/projects/{}/files/{}",
                c.project, c.file
            )),
            Source::Modrinth(m) => m.downloads.iter().find_map(|s| {
                modrinth_ids(s).map(|(p, _)| format!("https://modrinth.com/project/{p}"))
            }),
        }
    }
    pub fn project_page(&self) -> Option<String> {
        match &self.source {
            Source::CurseForge(c) => {
                Some(format!("https://www.curseforge.com/projects/{}", c.project))
            }
            Source::Modrinth(_) => self.author_page(),
        }
    }
}

/// Keep only simple provider identifiers when deriving an external page or local provenance.
pub fn modrinth_ids(url: &str) -> Option<(&str, &str)> {
    let mut parts = url
        .strip_prefix("https://cdn.modrinth.com/data/")?
        .split('/');
    let project = parts.next()?;
    if parts.next()? != "versions" {
        return None;
    }
    let version = parts.next()?;
    let file = parts.next()?;
    (valid_token(project) && valid_token(version) && !file.is_empty() && parts.next().is_none())
        .then_some((project, version))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthIndex {
    pub format_version: u32,
    pub game: String,
    pub version_id: String,
    pub name: String,
    pub dependencies: BTreeMap<String, String>,
    pub files: Vec<ModrinthFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthFile {
    pub path: String,
    pub file_size: u64,
    pub hashes: Hashes,
    pub downloads: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Environment>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hashes {
    pub sha1: String,
    pub sha512: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Environment {
    pub client: Requirement,
    pub server: Requirement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Requirement {
    Required,
    Optional,
    Unsupported,
}

impl ModrinthIndex {
    pub fn for_entry(entry: &Entry, release: String, files: Vec<ModrinthFile>) -> Self {
        let mut dependencies = BTreeMap::from([("minecraft".into(), entry.version.clone())]);
        if let Some(l) = &entry.loader {
            let key = match l.kind {
                Kind::Fabric => "fabric-loader",
                Kind::Quilt => "quilt-loader",
                Kind::NeoForge => "neoforge",
                Kind::Forge => "forge",
            };
            dependencies.insert(key.into(), l.version.clone());
        }
        Self {
            format_version: 1,
            game: "minecraft".into(),
            version_id: release,
            name: entry.name.clone(),
            dependencies,
            files,
        }
    }
    pub fn parse(bytes: &[u8]) -> Result<Description> {
        let index: Self = parse(bytes)?;
        if index.format_version != 1
            || index.game != "minecraft"
            || index.version_id.trim().is_empty()
        {
            return Err("Требуется пакет Modrinth для Minecraft с форматом 1".into());
        }
        let game = index
            .dependencies
            .get("minecraft")
            .ok_or("В пакете не указана версия Minecraft")?;
        let mut loader = None;
        for (key, value) in &index.dependencies {
            let kind = match key.as_str() {
                "minecraft" => continue,
                "fabric-loader" => Kind::Fabric,
                "quilt-loader" => Kind::Quilt,
                "neoforge" => Kind::NeoForge,
                "forge" => Kind::Forge,
                _ => return Err(format!("Неизвестный компонент {key}")),
            };
            set_loader(&mut loader, kind, value, game)?;
        }
        let mut result = Description::new(Format::Modrinth, &index.name, game, loader)?;
        result.release = Some(clean_name(&index.version_id));
        let mut names = Paths::default();
        let mut payloads = BTreeMap::new();
        let mut server_only = 0;
        for mut file in index.files {
            names.add(&file.path, false, file.file_size)?;
            let side = file
                .env
                .as_ref()
                .map(|e| e.client)
                .unwrap_or(Requirement::Required);
            if side == Requirement::Unsupported {
                server_only += 1;
                continue;
            }
            if !matches!(
                classify(&file.path),
                Group::Content | Group::Settings | Group::Data
            ) {
                return Err(format!("Файл вне разрешённых папок игры — {}", file.path));
            }
            if file.file_size == 0
                || !Checksum::Sha512(file.hashes.sha512.clone()).valid()
                || !Checksum::Sha1(file.hashes.sha1.clone()).valid()
            {
                return Err(format!(
                    "В описании {} требуется размер, SHA-512 и SHA-1",
                    file.path
                ));
            }
            file.hashes.sha1.make_ascii_lowercase();
            file.hashes.sha512.make_ascii_lowercase();
            let identity = (file.file_size, file.hashes.sha1.clone());
            if let Some(previous) = payloads.insert(file.hashes.sha512.clone(), identity.clone())
                && identity != previous
            {
                return Err(format!(
                    "Различные размеры или SHA-1 при одинаковом SHA-512 — {}",
                    file.path
                ));
            }
            if file.downloads.len() > 16
                || file.downloads.iter().any(|url| {
                    url.len() > 4096
                        || !url.starts_with("https://")
                        || url.chars().any(|c| c.is_control() || c.is_whitespace())
                })
            {
                return Err(format!("Некорректная ссылка для {}", file.path));
            }
            result.files.push(Remote {
                required: side == Requirement::Required,
                source: Source::Modrinth(file),
            });
        }
        if server_only != 0 {
            result
                .notes
                .push(format!("Пропущено серверных файлов — {server_only}"))
        }
        Ok(result)
    }
}

fn parse<'de, T: Deserialize<'de>>(bytes: &'de [u8]) -> Result<T> {
    if bytes.len() as u64 > MAX_INDEX {
        return Err("Слишком большой файл описания сборки".into());
    }
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        .map_err(|e| format!("Неверное описание сборки. {e}"))
}

fn set_loader(slot: &mut Option<Loader>, kind: Kind, version: &str, game: &str) -> Result<()> {
    let version = if kind == Kind::Forge {
        version.strip_prefix(&format!("{game}-")).unwrap_or(version)
    } else {
        version
    };
    let loader = Loader::new(kind, version)?;
    if slot.replace(loader).is_some() {
        return Err("В сборке указано несколько загрузчиков".into());
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct CurseFile {
    pub project: u64,
    pub file: u64,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub sha1: Option<String>,
    pub md5: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseManifest {
    manifest_type: String,
    manifest_version: u32,
    name: String,
    version: Option<String>,
    overrides: Option<String>,
    minecraft: CurseGame,
    files: Vec<CurseEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseGame {
    version: String,
    #[serde(default)]
    mod_loaders: Vec<CurseLoader>,
}
#[derive(Deserialize)]
struct CurseLoader {
    id: String,
    #[serde(default)]
    primary: bool,
}
#[derive(Deserialize)]
struct CurseEntry {
    #[serde(rename = "projectID", alias = "projectId")]
    project: u64,
    #[serde(rename = "fileID", alias = "fileId")]
    file: u64,
    required: Option<bool>,
    #[serde(rename = "fileName")]
    name: Option<String>,
    #[serde(rename = "fileLength", alias = "fileSize")]
    size: Option<u64>,
    sha1: Option<String>,
    md5: Option<String>,
    #[serde(default)]
    hashes: Vec<CurseHash>,
}
#[derive(Deserialize)]
struct CurseHash {
    algo: u32,
    value: String,
}

// Some exporters add the hash directly, others use CurseForge FileHash.
// Check every supplied value and never allow one representation to override another.
fn curse_hash(item: &CurseEntry, algorithm: u32) -> Result<Option<String>> {
    let (direct, size) = match algorithm {
        1 => (&item.sha1, 40),
        2 => (&item.md5, 32),
        _ => return Ok(None),
    };
    let mut result: Option<String> = None;
    for value in direct.iter().chain(
        item.hashes
            .iter()
            .filter(|h| h.algo == algorithm)
            .map(|h| &h.value),
    ) {
        if value.len() != size
            || !value.bytes().all(|c| c.is_ascii_hexdigit())
            || result
                .as_ref()
                .is_some_and(|old| !old.eq_ignore_ascii_case(value))
        {
            return Err(format!(
                "Неверная или противоречивая контрольная сумма файла CurseForge {}",
                item.file
            ));
        }
        result = Some(value.to_ascii_lowercase());
    }
    Ok(result)
}

pub fn curseforge(bytes: &[u8]) -> Result<Description> {
    let doc: CurseManifest = parse(bytes)?;
    if doc.manifest_version != 1 || doc.manifest_type != "minecraftModpack" {
        return Err("Неизвестный формат пакета CurseForge".into());
    }
    let game = &doc.minecraft.version;
    let mut loader = None;
    let mut loaders = doc.minecraft.mod_loaders;
    if loaders.iter().any(|l| l.primary) {
        loaders.retain(|l| l.primary)
    }
    for l in loaders {
        let (kind, version) =
            l.id.split_once('-')
                .ok_or("Загрузчик CurseForge без версии")?;
        if kind == "vanilla" {
            continue;
        }
        set_loader(&mut loader, kind.parse()?, version, game)?;
    }
    let mut result = Description::new(Format::CurseForge, &doc.name, game, loader)?;
    result.release = doc.version.as_deref().map(clean_name);
    if let Some(prefix) = doc.overrides {
        let prefix = prefix.strip_suffix('/').unwrap_or(&prefix);
        validate_path(prefix)?;
        result.overrides = prefix.to_owned();
    }
    let mut seen = BTreeSet::new();
    if doc.files.len() > MAX_ENTRIES {
        return Err("Слишком много файлов CurseForge".into());
    }
    for item in doc.files {
        if item.project == 0 || item.file == 0 || !seen.insert((item.project, item.file)) {
            return Err("Повторяющийся или пустой идентификатор CurseForge".into());
        }
        let sha1 = curse_hash(&item, 1)?;
        let md5 = curse_hash(&item, 2)?;
        if item
            .name
            .as_deref()
            .is_some_and(|s| s.contains('/') || validate_path(s).is_err())
            || item.size.is_some_and(|s| s == 0 || s > MAX_FILE)
        {
            return Err(format!("Неверное описание файла CurseForge {}", item.file));
        }
        result.files.push(Remote {
            required: item.required.unwrap_or(true),
            source: Source::CurseForge(CurseFile {
                project: item.project,
                file: item.file,
                name: item.name,
                size: item.size,
                sha1,
                md5,
            }),
        });
    }
    if !result.files.is_empty() {
        result.notes.push("CurseForge часто указывает только номера проекта и файла. Без контрольной суммы проверьте номер на странице автора перед выбором.".into());
    }
    Ok(result)
}

#[derive(Deserialize)]
struct MultiPack {
    #[serde(rename = "formatVersion")]
    version: u32,
    components: Vec<Component>,
}
#[derive(Deserialize)]
struct Component {
    uid: String,
    version: Option<String>,
    #[serde(rename = "cachedVersion")]
    cached: Option<String>,
    #[serde(default, rename = "dependencyOnly")]
    dependency_only: bool,
}

pub fn multimc(cfg: &str, index: Option<&[u8]>, fallback: &str) -> Result<Description> {
    let mut options = BTreeMap::new();
    let mut general = true;
    for line in cfg.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.starts_with('[') {
            general = line.eq_ignore_ascii_case("[General]");
            continue;
        }
        if general && let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if matches!(
                key,
                "name"
                    | "IntendedVersion"
                    | "MinecraftVersion"
                    | "iconKey"
                    | "OverrideMemory"
                    | "MaxMemAlloc"
            ) {
                options.insert(key, value.trim().trim_matches('"'));
            }
        }
    }
    let name = options.get("name").copied().unwrap_or(fallback);
    let mut warnings = Vec::new();
    let mut unsupported_components = Vec::new();
    let mut game = None;
    let mut names = Vec::new();
    if let Some(bytes) = index {
        let pack: MultiPack = parse(bytes)?;
        if pack.version != 1 {
            return Err("Неподдерживаемая версия mmc-pack.json".into());
        }
        for part in pack.components {
            let uid = part.uid;
            let value = part.version.filter(|v| !v.is_empty()).or(part.cached);
            let kind = match uid.as_str() {
                "net.minecraft" => {
                    if game.is_some() {
                        return Err("В сборке несколько версий Minecraft".into());
                    }
                    game = value;
                    continue;
                }
                "net.fabricmc.fabric-loader" => Kind::Fabric,
                "org.quiltmc.quilt-loader" => Kind::Quilt,
                "net.minecraftforge" => Kind::Forge,
                "net.neoforged" | "net.neoforged.neoforge" => Kind::NeoForge,
                _ => {
                    if !part.dependency_only
                        && !matches!(
                            uid.as_str(),
                            "org.lwjgl" | "org.lwjgl3" | "net.fabricmc.intermediary"
                        )
                    {
                        warnings.push(format!("Не переносится компонент {}", clean_name(&uid)));
                        unsupported_components.push(uid);
                    }
                    continue;
                }
            };
            names.push((kind, value.ok_or("Отсутствует версия загрузчика")?));
        }
    }
    let game = game
        .as_deref()
        .or_else(|| {
            options
                .get("IntendedVersion")
                .or_else(|| options.get("MinecraftVersion"))
                .copied()
        })
        .ok_or("В сборке не указана версия Minecraft")?;
    let mut loader = None;
    for (kind, version) in names {
        if legacy(game) {
            continue;
        }
        set_loader(&mut loader, kind, &version, game)?;
    }
    let mut result = Description::new(Format::MultiMc, name, game, loader)?;
    result.unsupported_components = unsupported_components;
    if options
        .get("OverrideMemory")
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || *v == "1")
    {
        result.memory_mib = options
            .get("MaxMemAlloc")
            .and_then(|v| v.parse().ok())
            .filter(|&v| validate_memory(v).is_ok());
        if result.memory_mib.is_none() {
            warnings.push("Некорректный лимит памяти заменён настройкой библиотеки".into());
        }
    }
    result.cover_key = options
        .get("iconKey")
        .copied()
        .filter(|v| valid_id(v) && *v != "default")
        .map(str::to_owned);
    warnings.push("Переносятся только игровые файлы, название, обложка и лимит памяти. Профили, команды запуска и настройки Java будут взяты из LolyMC.".into());
    result.notes.extend(warnings);
    Ok(result)
}

/// A map also tracks implicit parents, so "a/B" and "A/c" cannot diverge by OS.
#[derive(Default)]
pub struct Paths {
    seen: BTreeMap<String, (String, bool)>,
    count: usize,
    bytes: u64,
}
pub fn validate_path(path: &str) -> Result<()> {
    if path.len() > 1024
        || path.split('/').count() > 48
        || path.split('/').any(|p| p.len() > 255)
        || !safe_relative(path)
        || path
            .chars()
            .any(|ch| matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(format!(
            "Недопустимый путь в сборке — {}",
            path.chars()
                .filter(|c| !c.is_control())
                .take(140)
                .collect::<String>()
        ));
    }
    Ok(())
}
impl Paths {
    /// Also count files which still need a user-supplied filename.
    pub fn reserve(&mut self, size: u64) -> Result<()> {
        if size > MAX_FILE
            || self.bytes > MAX_TOTAL - size
            || self.count >= MAX_ENTRIES
            || self.seen.len() >= MAX_ENTRIES * 2
        {
            return Err("Превышен лимит размера или количества файлов сборки".into());
        }
        self.bytes += size;
        self.count += 1;
        Ok(())
    }

    pub fn add(&mut self, path: &str, dir: bool, size: u64) -> Result<()> {
        validate_path(path)?;
        self.reserve(size)?;
        let mut parts = path.split('/').peekable();
        let mut key = String::new();
        while let Some(part) = parts.next() {
            if !key.is_empty() {
                key.push('/')
            }
            key.push_str(part);
            let is_dir = parts.peek().is_some() || dir;
            let folded = key.to_lowercase();
            if let Some((old, was_dir)) = self.seen.get(&folded) {
                if *old != key || !*was_dir || !is_dir {
                    return Err(format!("Конфликт имён файлов — {old} и {path}"));
                }
            } else {
                self.seen.insert(folded, (key.clone(), is_dir));
            }
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Group {
    Content,
    Settings,
    Data,
    Omit,
}

/// An instance is also a launcher data directory. Packs never write launcher state.
pub fn classify(path: &str) -> Group {
    let lower = path.to_ascii_lowercase();
    let filename = lower.rsplit('/').next().unwrap_or_default();
    if lower.split('/').any(|s| {
        s.starts_with('.')
            || s.starts_with("lolymc.")
            || matches!(
                s,
                "accounts"
                    | "auth"
                    | "oauth"
                    | "authme"
                    | "credentials"
                    | "passwords"
                    | "secrets"
                    | "tokens"
                    | "sessions"
                    | "cache"
                    | "logs"
                    | "crash-reports"
                    | "backups"
                    | "launcher_profiles.json"
            )
    }) || [
        "token",
        "password",
        "account",
        "oauth",
        "credential",
        "secret",
        "apikey",
        "api_key",
        "privatekey",
        "authlib",
        "authme",
    ]
    .iter()
    .any(|word| filename.contains(word))
        || matches!(
            filename,
            "session.lock"
                | "servers.dat"
                | "servers.dat_old"
                | "instance.cfg"
                | "mmc-pack.json"
                | "usercache.json"
                | "options.txt.bak"
        )
        || matches!(
            filename.rsplit('.').next(),
            Some(
                "bat"
                    | "cmd"
                    | "ps1"
                    | "vbs"
                    | "sh"
                    | "msi"
                    | "exe"
                    | "dll"
                    | "dylib"
                    | "so"
                    | "com"
                    | "scr"
                    | "lnk"
                    | "desktop"
                    | "url"
                    | "key"
                    | "pem"
                    | "pfx"
                    | "kdbx"
            )
        )
    {
        return Group::Omit;
    }
    match lower.split_once('/') {
        Some(("mods", _))
            if [".jar", ".zip", ".jar.disabled", ".zip.disabled"]
                .iter()
                .any(|ext| filename.ends_with(ext)) =>
        {
            Group::Content
        }
        Some(("resourcepacks" | "shaderpacks", _)) => Group::Content,
        Some(("saves" | "screenshots", _)) => Group::Data,
        Some((
            "config"
            | "defaultconfigs"
            | "configs"
            | "kubejs"
            | "scripts"
            | "resourcepackoverrides"
            | "patchouli_books"
            | "global_packs"
            | "datapacks"
            | "openloader"
            | "emotes"
            | "schematics"
            | "structures"
            | "resources",
            _,
        )) => Group::Settings,
        None if matches!(
            filename,
            "options.txt" | "optionsof.txt" | "optionsshaders.txt" | "config.json" | "icon.png"
        ) =>
        {
            Group::Settings
        }
        _ => Group::Omit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_reports_only_unknown_primary_components() {
        let mmc = br#"{"formatVersion":1,"components":[
          {"uid":"net.minecraft","version":"1.21.1"},
          {"uid":"org.lwjgl3","version":"3.3.2"},
          {"uid":"net.fabricmc.fabric-loader","cachedVersion":"0.16.0"},
          {"uid":"helper","dependencyOnly":true},
          {"uid":"other.launcher","version":"1.2"}
        ]}"#;
        let item = multimc("name=Test\nPreLaunchCommand=ignored", Some(mmc), "fallback").unwrap();
        assert_eq!(item.unsupported_components, ["other.launcher"]);
        assert_eq!(item.loader.unwrap().version, "0.16.0");
        assert!(item.notes.iter().all(|n| !n.contains("ignored")));
    }
}
