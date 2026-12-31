//! Keep the API credential on the worker. Binary downloads use a separate
//! unauthenticated client and only URLs explicitly provided by CurseForge.
use super::{Details, MAX_JSON, Order, PAGE_SIZE, Result, Search, Target, limit_display};
use crate::{downloads::local_path, launch::Cancel};
use lolymc_core::{
    content::Kind,
    modrinth::curseforge::{GAME, Mod, Release, class, loader},
};
use reqwest::{blocking::Client, header::HeaderValue};
use serde::{Deserialize, de::DeserializeOwned};
use std::{fs, io::Read, path::Path};

const API: &str = "https://api.curseforge.com/v1/";

pub(super) struct Api {
    client: Client,
    key: HeaderValue,
    #[cfg(test)]
    base: String,
}
#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
    pagination: Option<Pagination>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    total_count: usize,
}

impl Api {
    pub fn open(config: &Path) -> Result<Self> {
        let path = local_path(config, "curseforge.key")?;
        if !path.symlink_metadata()?.is_file() {
            return Err(tr!(cf_key_file).into());
        }
        let mut bytes = Vec::new();
        fs::File::open(&path)?.take(1025).read_to_end(&mut bytes)?;
        let value = bytes.trim_ascii();
        if bytes.len() > 1024 || value.is_empty() || !value.iter().all(u8::is_ascii_graphic) {
            return Err(tr!(cf_key_invalid).into());
        }
        let mut key = HeaderValue::from_bytes(value)?;
        key.set_sensitive(true);
        Ok(Self {
            client: crate::client()?,
            key,
            #[cfg(test)]
            base: API.into(),
        })
    }

    fn get<T: DeserializeOwned>(
        &self,
        route: &str,
        params: &[(&str, String)],
        cancel: &Cancel,
    ) -> Result<Envelope<T>> {
        cancel.check()?;
        #[cfg(not(test))]
        let base = API;
        #[cfg(test)]
        let base = &self.base;
        let mut response = self
            .client
            .get(format!("{base}{route}"))
            .query(params)
            .header("x-api-key", &self.key)
            .send()
            .map_err(|_| tr!(cf_network))?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(tr!(cf_denied).into());
        }
        if response.status().as_u16() == 429 {
            return Err(tr!(cf_retry).into());
        }
        if response.status() != 200 {
            return Err(format!("CurseForge HTTP {}", response.status().as_u16()).into());
        }
        let mut body = Vec::new();
        let mut buffer = [0; 16384];
        loop {
            cancel.check()?;
            let n = response.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            if body.len() + n > MAX_JSON as usize {
                return Err(tr!(cf_overflow).into());
            }
            body.extend_from_slice(&buffer[..n]);
        }
        serde_json::from_slice(&body).map_err(|_| tr!(cf_invalid).into())
    }

    pub fn search(
        &self,
        target: &Target,
        cancel: &Cancel,
        query: &str,
        kind: Kind,
        order: Order,
        offset: usize,
    ) -> Result<Search> {
        if offset >= 10000 {
            return Err(tr!(cf_limit).into());
        }
        let limit = PAGE_SIZE.min(10000 - offset);
        let mut params = vec![
            ("gameId", GAME.to_string()),
            ("classId", class(kind).to_string()),
            ("gameVersion", target.game().into()),
            ("searchFilter", query.into()),
            ("index", offset.to_string()),
            ("pageSize", limit.to_string()),
            ("sortOrder", "desc".into()),
            (
                "sortField",
                match order {
                    Order::Relevance => "1",
                    Order::Downloads => "6",
                    Order::Updated => "3",
                    Order::Newest => "11",
                }
                .into(),
            ),
        ];
        if let Some(loader) = loader(target, kind)? {
            params.push(("modLoaderType", loader.to_string()));
        }
        let response = self.get::<Vec<Mod>>("mods/search", &params, cancel)?;
        let total_hits = response
            .pagination
            .map_or(response.data.len(), |p| p.total_count.min(10000));
        let hits = response
            .data
            .into_iter()
            .take(limit)
            .filter_map(|m| m.project().ok())
            .filter(|p| p.kind() == Ok(kind))
            .map(|mut p| {
                limit_display(&mut p);
                p
            })
            .collect();
        Ok(Search { hits, total_hits })
    }

    pub fn details(&self, target: &Target, cancel: &Cancel, id: &str) -> Result<Details> {
        let number = id.parse::<u64>()?;
        if number == 0 || number.to_string() != id {
            return Err("Invalid CurseForge ID".into());
        }
        let info = self
            .get::<Mod>(&format!("mods/{number}"), &[], cancel)?
            .data;
        if info.id != number {
            return Err("Unexpected CurseForge project".into());
        }
        let distributed = info.distributed();
        let mut project = info.project()?;
        limit_display(&mut project);
        let mut choices = vec![];
        if distributed {
            let mut params = vec![
                ("gameVersion", target.game().into()),
                ("pageSize", "50".to_string()),
            ];
            if let Some(loader) = loader(target, project.kind()?)? {
                params.push(("modLoaderType", loader.to_string()));
            }
            let files =
                self.get::<Vec<Release>>(&format!("mods/{number}/files"), &params, cancel)?;
            choices = files
                .data
                .into_iter()
                .take(50)
                .filter_map(|f| f.select(target, &project).ok())
                .collect();
            choices.sort_by(|a, b| b.published.cmp(&a.published));
        }
        Ok(Details { project, choices })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lolymc_core::{
        content::Origin,
        instances::Entry,
        modrinth::{Request, Resolution, Resolver},
    };
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    fn mock(bodies: Vec<String>) -> (Api, std::thread::JoinHandle<Vec<String>>) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("curseforge.key"), "test-only\n").unwrap();
        let mut api = Api::open(dir.path()).unwrap();
        assert!(api.key.is_sensitive());
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        api.base = format!("http://{}/v1/", socket.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut requests = vec![];
            for body in bodies {
                let (mut stream, _) = socket.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let path = lines.next().unwrap().unwrap();
                assert!(!path.contains("test-only"));
                requests.push(path);
                assert!(
                    lines
                        .map(|l| l.unwrap())
                        .take_while(|l| !l.is_empty())
                        .any(|l| l == "x-api-key: test-only")
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
            requests
        });
        (api, worker)
    }
    fn project(allowed: bool) -> serde_json::Value {
        json!({"id":88,"name":"Example","gameId":432,"classId":12,"isAvailable":true,
             "allowModDistribution":allowed,"downloadCount":9,"authors":[],"summary":"Description"})
    }
    fn target() -> Target {
        Target::from_entry(&Entry::new("one".into(), "Example".into(), "1.21".into())).unwrap()
    }
    #[test]
    fn search_and_select_only_explicit_verified_files() {
        let mut files = vec![
            json!({"id":1500,"gameId":432,"modId":88,"fileDate":"2026-01-02","fileLength":42,
              "isAvailable":true,"fileName":"example.zip","displayName":"Example 1","releaseType":1,
              "gameVersions":["1.21"],"downloadUrl":"https://edge.forgecdn.net/files/1/500/example.zip",
              "hashes":[{"algo":1,"value":"a".repeat(40)}],"dependencies":[{"modId":99,"relationType":3}]}),
        ];
        for (field, invalid) in [
            ("modId", json!(99)),
            ("downloadUrl", json!(null)),
            ("downloadUrl", json!("https://example.com/a.zip")),
            ("hashes", json!([])),
            ("gameVersions", json!(["1.20"])),
            ("fileName", json!("../out.zip")),
        ] {
            let mut bad = files[0].clone();
            bad[field] = invalid;
            files.push(bad);
        }
        let (api, worker) = mock(vec![
            json!({"data":[project(true)],"pagination":{"totalCount":1}}).to_string(),
            json!({"data":project(true)}).to_string(),
            json!({"data":files}).to_string(),
        ]);
        let cancel = Cancel::default();
        let results = api
            .search(
                &target(),
                &cancel,
                "a&b",
                Kind::ResourcePack,
                Order::Downloads,
                0,
            )
            .unwrap();
        assert_eq!(results.hits[0].title, "Example");
        let choices = api.details(&target(), &cancel, "88").unwrap().choices;
        let requests = worker.join().unwrap();
        assert!(requests[0].contains("searchFilter=a%26b"));
        assert!(requests[0].contains("classId=12"));
        assert!(requests[2].starts_with("GET /v1/mods/88/files?"));
        assert_eq!(choices.len(), 1);
        assert_eq!(
            choices[0].origin(),
            Origin::CurseForge {
                project: 88,
                file: 1500
            }
        );
        let inventory = Default::default();
        let mut resolver = Resolver::new(choices[0].clone(), None, &inventory).unwrap();
        assert!(
            matches!(resolver.advance(None).unwrap(),Resolution::Need(Request::Project(p)) if p=="99")
        );
    }
    #[test]
    fn restricted_projects_never_request_files() {
        let (api, worker) = mock(vec![json!({"data":project(false)}).to_string()]);
        let details = api.details(&target(), &Cancel::default(), "88").unwrap();
        assert!(details.choices.is_empty());
        assert_eq!(worker.join().unwrap().len(), 1);
    }
}
