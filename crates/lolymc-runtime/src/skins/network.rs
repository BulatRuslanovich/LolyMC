use super::*;
use reqwest::{
    StatusCode,
    blocking::{Client, Response, multipart},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use url::Url;

const QUEUE: &str = "https://api.mineskin.org/v2/queue";
const ENDPOINT: &str = "/api/lolymc/skin";
fn invalid_message() -> &'static str {
    tr!(network_enter_lolyskin_in_game_and)
}
fn network_message() -> &'static str {
    tr!(network_cannot_reach_mineskin_check_your)
}

pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("LolyMC/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build()?)
}

fn body(response: Response) -> Result<Value> {
    let mut bytes = vec![];
    response
        .take(131073)
        .read_to_end(&mut bytes)
        .map_err(|_| tr!(network_incomplete_service_response_please_retry))?;
    if bytes.len() > 131072 {
        return Err(tr!(network_service_response_too_large).into());
    }
    Ok(serde_json::from_slice(&bytes).map_err(|_| tr!(network_invalid_response_from_service))?)
}

enum Step {
    Ready(String),
    Pending(String),
}
fn step(data: &Value) -> Result<Step> {
    let job = &data["job"];
    match job["status"].as_str() {
        Some("completed") => {
            let id = data["skin"]["uuid"]
                .as_str()
                .or_else(|| job["result"].as_str())
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
                .ok_or(tr!(network_mineskin_did_not_return_a))?;
            Ok(Step::Ready(id.simple().to_string()))
        }
        Some("waiting" | "active") => {
            let id = job["id"]
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 128
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                })
                .ok_or(tr!(network_could_not_check_the_mineskin))?;
            Ok(Step::Pending(id.into()))
        }
        _ => Err(tr!(network_mineskin_could_not_generate_a).into()),
    }
}

/// Generate once per saved texture/model. The only upload is a fresh, metadata-free PNG.
pub fn publish(skin: &mut Skin) -> Result<()> {
    if skin.published.is_some() {
        return Ok(());
    }
    let client = client()?;
    let image = multipart::Part::bytes(skin.png()?)
        .file_name("skin.png")
        .mime_str("image/png")?;
    let form = multipart::Form::new()
        .part("file", image)
        .text("variant", skin.model.name())
        .text("visibility", "unlisted");
    let start = Instant::now();
    let mut request = client.post(QUEUE).multipart(form);
    loop {
        let response = request.send().map_err(|_| network_message())?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(tr!(network_mineskin_rate_limit_reached_try).into());
        }
        if !response.status().is_success() {
            return Err(tr!(
                network_mineskin_rejected_the_skin_http,
                response.status().as_u16()
            )
            .into());
        }
        match step(&body(response)?)? {
            Step::Ready(id) => {
                skin.published = Some(id);
                return Ok(());
            }
            Step::Pending(id) => {
                if start.elapsed() >= Duration::from_secs(75) {
                    return Err(tr!(network_mineskin_request_timed_out).into());
                }
                std::thread::sleep(Duration::from_millis(1500));
                request = client.get(format!("{QUEUE}/{id}"));
            }
        }
    }
}

/// A short-lived, single-player capability copied from the server chat.
#[derive(Clone)]
pub struct Link {
    endpoint: Url,
    player: String,
    token: String,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("host", &self.host())
            .finish_non_exhaustive()
    }
}

impl Link {
    pub fn parse(raw: &str, nick: &str) -> Result<Self> {
        if raw.len() > 400 {
            return Err(invalid_message().into());
        }
        let (endpoint, pair) = raw.trim().split_once('#').ok_or(invalid_message())?;
        let (player, token) = pair.split_once('.').ok_or(invalid_message())?;
        let url = Url::parse(endpoint).map_err(|_| invalid_message())?;
        let domain = url.domain().ok_or(invalid_message())?;
        if !domain.contains('.')
            || endpoint != format!("https://{domain}{ENDPOINT}")
            || !valid_id(token)
        {
            return Err(invalid_message().into());
        }
        if player != nick || offline_id(player).is_err() {
            return Err(tr!(network_your_in_game_name_does).into());
        }
        Ok(Self {
            endpoint: url,
            player: player.into(),
            token: token.into(),
        })
    }
    pub fn host(&self) -> &str {
        self.endpoint.host_str().unwrap_or_default()
    }
    fn request(
        &self,
        client: &Client,
        nick: &str,
        skin: &Skin,
    ) -> Result<reqwest::blocking::RequestBuilder> {
        if nick != self.player {
            return Err(tr!(network_active_profile_changed).into());
        }
        let id = skin
            .published
            .as_deref()
            .filter(|s| valid_id(s))
            .ok_or(tr!(network_generate_a_skin_in_mineskin))?;
        let data = json!({"player":nick,"skin":id,"model":skin.model.name()});
        Ok(client
            .post(self.endpoint.clone())
            .header("Origin", self.endpoint.origin().ascii_serialization())
            .header("Content-Type", "application/json")
            .bearer_auth(&self.token)
            .body(serde_json::to_vec(&data)?))
    }
    pub fn apply(&self, nick: &str, skin: &Skin) -> Result<()> {
        let response = self
            .request(&client()?, nick, skin)?
            .send()
            .map_err(|_| tr!(network_could_not_reach_the_server))?;
        if response.status() == StatusCode::FORBIDDEN {
            return Err(tr!(network_link_expired_request_a_new).into());
        }
        if response.status() != StatusCode::ACCEPTED || body(response)?["queued"] != true {
            return Err(tr!(network_the_server_did_not_confirm).into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "0123456789abcdef0123456789abcdef";
    const TOKEN: &str = "aaaaaaaaaaaaaaaabbbbbbbbbbbbbbbb";

    fn sample() -> Skin {
        let mut texture = Pixels::new(64, 64);
        texture[(8, 8)] = image::Rgba([1, 2, 3, 255]);
        texture[(40, 8)] = image::Rgba([30, 31, 32, 255]);
        Skin {
            texture,
            model: Model::Classic,
            published: Some(ID.into()),
        }
    }

    #[test]
    fn queue_only_returns_validated_ids_and_reuses_generated_skin() {
        let pending = json!({"job":{"status":"waiting","id":"a-job_1"}});
        assert!(matches!(step(&pending), Ok(Step::Pending(id)) if id=="a-job_1"));
        assert!(step(&json!({"job":{"status":"active","id":"../skins"}})).is_err());
        assert!(step(&json!({"job":{"status":"failed","result":ID}})).is_err());
        assert!(step(&json!({"job":{"status":"completed","result":"malformed"}})).is_err());
        let reply = json!({"job":{"status":"completed"},"skin":{"uuid":"01234567-89ab-cdef-0123-456789abcdef"}});
        assert!(matches!(step(&reply),Ok(Step::Ready(id)) if id==ID));
        let mut skin = sample();
        publish(&mut skin).unwrap();
        assert_eq!(
            skin.command().unwrap(),
            format!("/skin url \"https://minesk.in/{ID}\" classic")
        );
        skin.set_model(Model::Slim);
        assert!(skin.command().is_none());
    }

    #[test]
    fn server_receives_only_profile_model_and_id_after_pairing() {
        let url = format!("https://panel.example.org{ENDPOINT}#Alex.{TOKEN}");
        let link = Link::parse(&url, "Alex").unwrap();
        assert!(!format!("{link:?}").contains(TOKEN));
        for bad in [
            url.replace("https:", "http:"),
            url.replace("panel.", "user@panel."),
            url.replace("panel.example.org", "127.0.0.1"),
            url.replace(ENDPOINT, "/api/action"),
            url.replace(ENDPOINT, "/api/lolymc/skin?query"),
            url.replace(TOKEN, "wrong"),
        ] {
            assert!(Link::parse(&bad, "Alex").is_err());
        }
        assert!(Link::parse(&url, "Other").is_err());
        let client = client().unwrap();
        let skin = sample();
        assert!(link.request(&client, "Other", &skin).is_err());
        let req = link
            .request(&client, "Alex", &skin)
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(
            req.url().as_str(),
            "https://panel.example.org/api/lolymc/skin"
        );
        assert_eq!(req.headers()["origin"], "https://panel.example.org");
        assert_eq!(req.headers()["authorization"], format!("Bearer {TOKEN}"));
        let payload: Value =
            serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(
            payload,
            json!({"player":"Alex","skin":ID,"model":"classic"})
        );
    }

    #[test]
    fn stores_texture_model_and_second_layer_by_nickname() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let skin = sample();
        skin.save(root, "Alex").unwrap();
        assert!(Skin::load(root, "Other").unwrap().is_none());
        let loaded = Skin::load(root, "Alex").unwrap().unwrap();
        assert_eq!(loaded.texture(), skin.texture());
        assert_eq!(loaded.head()[(0, 0)].0, [30, 31, 32, 255]);
        assert_eq!(loaded.command(), skin.command());
        Skin::remove(root, "Alex").unwrap();
        assert!(Skin::load(root, "Alex").unwrap().is_none());
    }

    #[test]
    fn only_skin_pngs_load_and_legacy_arms_stay_classic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("игрок.png");
        for (w, h) in [(63, 64), (64, 33), (128, 128), (64, 32), (64, 64)] {
            Pixels::from_pixel(w, h, image::Rgba([150, 152, 42, 255]))
                .save(&path)
                .unwrap();
            let loaded = Skin::import(&path);
            if w == 64 && matches!(h, 32 | 64) {
                let mut skin = loaded.unwrap();
                skin.set_model(Model::Slim);
                assert_eq!(skin.model() == Model::Slim, h == 64);
            } else {
                assert!(loaded.is_err());
            }
        }
        Pixels::new(64, 64).save(&path).unwrap();
        assert!(Skin::import(&path).is_err());
        fs::write(&path, b"broken").unwrap();
        assert!(Skin::import(&path).is_err());
    }
}
