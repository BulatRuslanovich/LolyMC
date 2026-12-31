//! Verified, resumable downloads shared by Vanilla, runtimes and content providers.
use crate::{Result, launch::Cancel, storage::exclusive};
use lolymc_core::{
    install::{Artifact, Checksum},
    launch::safe_relative,
};
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

pub const MAX_CONNECTIONS: usize = 6;

#[derive(Debug, Clone)]
pub struct Transfer {
    pub files: usize,
    pub total_files: usize,
    pub bytes: u64,
    pub total_bytes: u64,
    pub current: String,
}

pub fn allowed(url: &Url) -> bool {
    #[cfg(test)]
    if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") {
        return true;
    }
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    matches!(
        url.host_str(),
        Some(
            "piston-meta.mojang.com"
                | "piston-data.mojang.com"
                | "launchermeta.mojang.com"
                | "libraries.minecraft.net"
                | "resources.download.minecraft.net"
                | "api.adoptium.net"
                | "release-assets.githubusercontent.com"
                | "objects.githubusercontent.com"
                | "meta.fabricmc.net"
                | "maven.fabricmc.net"
                | "meta.quiltmc.org"
                | "maven.quiltmc.org"
                | "maven.neoforged.net"
                | "maven.minecraftforge.net"
                | "repo.maven.apache.org"
                | "api.modrinth.com"
                | "cdn.modrinth.com"
                | "edge.forgecdn.net"
                | "mediafilez.forgecdn.net"
        )
    ) || (url.host_str() == Some("github.com")
        && url.path().starts_with("/adoptium/temurin")
        && url.path().contains("-binaries/releases/download/"))
}

pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!(
            "LolyMC/",
            env!("CARGO_PKG_VERSION"),
            " (Minecraft launcher)"
        ))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 5 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?)
}
pub fn get_bytes(client: &Client, url: &str, max: u64) -> Result<Vec<u8>> {
    get_bytes_cancel(client, url, max, &Cancel::default())
}

pub fn get_bytes_cancel(client: &Client, url: &str, max: u64, cancel: &Cancel) -> Result<Vec<u8>> {
    let source = Url::parse(url)?;
    if !allowed(&source) {
        return Err("unsupported download source".into());
    }
    let host = source.host_str().unwrap_or("?");
    for attempt in 0..3 {
        cancel.check()?;
        if attempt > 0 {
            for _ in 0..(attempt * 4) {
                thread::sleep(Duration::from_millis(50));
                cancel.check()?;
            }
        }
        let mut res = match client.get(url).send() {
            Ok(res) => res,
            Err(e) if attempt < 2 && (e.is_timeout() || e.is_connect() || e.is_request()) => {
                continue;
            }
            Err(e) => return Err(format!("{host}: {}", e.without_url()).into()),
        };
        let status = res.status();
        if status != StatusCode::OK {
            if attempt < 2 && (status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT) {
                continue;
            }
            if status == StatusCode::TOO_MANY_REQUESTS {
                let retry = res
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .or_else(|| res.headers().get("X-Ratelimit-Reset"))
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok());
                let when =
                    retry.map_or_else(|| tr!(downloads_later).into(), |s| tr!(downloads_in_s, [s]));
                let message = tr!(downloads_limited_requests_try_again_http, [host, when]);
                return Err(message.into());
            }
            return Err(format!("HTTP {status} from {host}").into());
        }
        if res.content_length().is_some_and(|n| n > max) {
            return Err("response exceeds size limit".into());
        }
        let mut data = Vec::new();
        let mut buf = [0; 32 * 1024];
        loop {
            cancel.check()?;
            match res.read(&mut buf) {
                Ok(0) => return Ok(data),
                Ok(n) => {
                    if data.len() as u64 + n as u64 > max {
                        return Err("response exceeds size limit".into());
                    }
                    data.extend_from_slice(&buf[..n]);
                }
                Err(_) if attempt < 2 => break,
                Err(e) => return Err(format!("{host}: {e}").into()),
            }
        }
    }
    Err(format!("{host} unavailable").into())
}

pub fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes directory junctions.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Root is explicitly chosen by the user. Never follow links below it.
pub fn local_path(root: &Path, rel: &str) -> Result<PathBuf> {
    if !safe_relative(rel) {
        return Err(format!("invalid path: {rel}").into());
    }
    let mut path = root.to_path_buf();
    for segment in rel.split('/') {
        path.push(segment);
        match path.symlink_metadata() {
            Ok(meta) if is_link(&meta) => return Err(format!("linked path: {rel}").into()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(root.join(rel)),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}

fn digest<D: Digest>(file: File, cancel: &Cancel) -> Result<String> {
    use std::fmt::Write as _;
    let mut reader = BufReader::with_capacity(128 * 1024, file);
    let mut digest = D::new();
    loop {
        use std::io::BufRead;
        cancel.check()?;
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        digest.update(buf);
        let len = buf.len();
        reader.consume(len);
    }
    let mut out = String::new();
    for b in digest.finalize() {
        write!(out, "{b:02x}")?
    }
    Ok(out)
}

pub fn sha256(path: &Path, cancel: &Cancel) -> Result<Checksum> {
    Ok(Checksum::Sha256(digest::<Sha256>(
        File::open(path)?,
        cancel,
    )?))
}
pub fn matches_file(
    path: &Path,
    checksum: &Checksum,
    size: Option<u64>,
    cancel: &Cancel,
) -> Result<bool> {
    let metadata = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    if is_link(&metadata) || !metadata.is_file() {
        return Err(format!("not a regular file: {}", path.display()).into());
    }
    if size.is_some_and(|s| metadata.len() != s) {
        return Ok(false);
    }
    let file = File::open(path)?;
    let actual = match checksum {
        Checksum::Sha1(_) => digest::<Sha1>(file, cancel)?,
        Checksum::Sha256(_) => digest::<Sha256>(file, cancel)?,
        Checksum::Sha512(_) => digest::<Sha512>(file, cancel)?,
    };
    Ok(actual.eq_ignore_ascii_case(checksum.hex()))
}

pub fn missing(
    root: &Path,
    files: Vec<Artifact>,
    cancel: &Cancel,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<Artifact>> {
    let mut result = Vec::new();
    let mut paths = HashSet::new();
    let total = files.len();
    for (n, item) in files.into_iter().enumerate() {
        cancel.check()?;
        item.validate()?;
        if !paths.insert(item.path.to_lowercase()) {
            return Err(format!("duplicate artifact {}", item.path).into());
        }
        if n % 64 == 0 {
            progress(n, total)
        }
        let path = local_path(root, &item.path)?;
        if !matches_file(&path, &item.checksum, Some(item.size), cancel)? {
            result.push(item)
        }
    }
    progress(total, total);
    Ok(result)
}

struct RateLimit {
    bytes_per_second: u64,
    next: Mutex<Instant>,
}
impl RateLimit {
    fn account(&self, bytes: usize, cancel: &Cancel) -> Result<()> {
        if self.bytes_per_second == 0 {
            return Ok(());
        }
        let deadline = {
            let mut cursor = self.next.lock().map_err(|_| "speed limiter unavailable")?;
            *cursor = (*cursor).max(Instant::now())
                + Duration::from_secs_f64(bytes as f64 / self.bytes_per_second as f64);
            *cursor
        };
        loop {
            cancel.check()?;
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                return Ok(());
            }
            thread::sleep(wait.min(Duration::from_millis(80)));
        }
    }
}

struct Queue<'a> {
    root: &'a Path,
    client: &'a Client,
    cancel: &'a Cancel,
    rate: RateLimit,
}

enum Event {
    Bytes(usize, u64),
    Done(usize),
    Failed(String),
}
impl Queue<'_> {
    fn transfer(
        &self,
        i: usize,
        file: &Artifact,
        tmp: &Path,
        tx: &mpsc::SyncSender<Event>,
    ) -> Result<()> {
        let mut start = match tmp.symlink_metadata() {
            Ok(meta) if meta.is_file() && !is_link(&meta) => meta.len(),
            Ok(_) => return Err("invalid partial download".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e.into()),
        };
        if start == file.size && matches_file(tmp, &file.checksum, Some(file.size), self.cancel)? {
            return Ok(());
        }
        if start >= file.size {
            start = 0
        }
        let mut request = self.client.get(&file.url);
        if start > 0 {
            request = request.header(RANGE, format!("bytes={start}-"))
        }
        let mut response = request.send().map_err(|e| e.without_url())?;
        match response.status() {
            StatusCode::OK => start = 0,
            StatusCode::PARTIAL_CONTENT => {
                let expected = format!(
                    "bytes {start}-{}/{}",
                    file.size.saturating_sub(1),
                    file.size
                );
                if response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    != Some(expected.as_str())
                {
                    File::create(tmp)?;
                    return Err("server returned a mismatched byte range".into());
                }
            }
            StatusCode::RANGE_NOT_SATISFIABLE => {
                File::create(tmp)?;
                return Err("range no longer available".into());
            }
            status => return Err(format!("HTTP {status}").into()),
        }
        if response
            .content_length()
            .is_some_and(|len| len != file.size - start)
        {
            return Err("unexpected response size".into());
        }
        let mut output = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(start == 0)
            .append(start > 0)
            .open(tmp)?;
        let mut buffer = [0; 64 * 1024];
        let mut count = start;
        loop {
            self.cancel.check()?;
            let n = response.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > file.size {
                return Err("download exceeds declared size".into());
            }
            self.rate.account(n, self.cancel)?;
            output.write_all(&buffer[..n])?;
            tx.send(Event::Bytes(i, count))?;
        }
        output.flush()?;
        drop(output);
        if count != file.size {
            return Err("truncated download".into());
        }
        if !matches_file(tmp, &file.checksum, Some(file.size), self.cancel)? {
            File::create(tmp)?;
            return Err("checksum mismatch".into());
        }
        Ok(())
    }
    fn download(&self, i: usize, file: &Artifact, tx: &mpsc::SyncSender<Event>) -> Result<()> {
        let target = local_path(self.root, &file.path)?;
        let tmp = local_path(
            self.root,
            &format!(
                ".lolymc-parts/{}-{}.part",
                file.checksum.hex(),
                crate::hash(file.path.as_bytes())
            ),
        )?;
        fs::create_dir_all(target.parent().ok_or("invalid target")?)?;
        for retry in 0..3 {
            self.cancel.check()?;
            match self.transfer(i, file, &tmp, tx) {
                Ok(()) => {
                    self.cancel.check()?;
                    fs::rename(&tmp, &target)?;
                    tx.send(Event::Done(i))?;
                    return Ok(());
                }
                Err(e) if retry == 2 => return Err(e),
                Err(_) => thread::sleep(Duration::from_millis(180 * (retry + 1))),
            }
        }
        Err("download failed".into())
    }
}

pub(crate) fn check_space(files: &[Artifact], available: u64) -> Result<u64> {
    let required = files
        .iter()
        .try_fold(0u64, |sum, f| sum.checked_add(f.size))
        .ok_or("size overflow")?;
    if available < required {
        return Err(format!("insufficient free disk space: downloads require {required} bytes, {available} available").into());
    }
    Ok(required)
}

/// Only install into managed paths. A failed transfer never replaces the previous file.
pub fn download(
    client: &Client,
    root: &Path,
    files: &[Artifact],
    limit_kib: u32,
    cancel: &Cancel,
    mut progress: impl FnMut(Transfer),
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    cancel.check()?;
    fs::create_dir_all(root)?;
    let parts = local_path(root, ".lolymc-parts")?;
    fs::create_dir_all(&parts)?;
    let _guard = exclusive(&local_path(root, ".lolymc-parts/write.lock")?)?;
    let mut paths = HashSet::new();
    for file in files {
        file.validate()?;
        if !allowed(&Url::parse(&file.url)?) || !paths.insert(file.path.to_lowercase()) {
            return Err(format!("invalid source or duplicate path: {}", file.path).into());
        }
    }
    let total_bytes = check_space(files, fs2::available_space(root)?)?;
    let queue = Queue {
        root,
        client,
        cancel,
        rate: RateLimit {
            bytes_per_second: u64::from(limit_kib) * 1024,
            next: Mutex::new(Instant::now()),
        },
    };
    let next = AtomicUsize::new(0);
    let (tx, rx) = mpsc::sync_channel(64);
    thread::scope(|scope| -> Result<()> {
        for _ in 0..files.len().min(MAX_CONNECTIONS) {
            let tx = tx.clone();
            let next = &next;
            let queue = &queue;
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    if let Err(e) = queue.download(i, file, &tx) {
                        next.store(files.len(), Ordering::Relaxed);
                        let _ = tx.send(Event::Failed(format!("{}: {e}", file.path)));
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut error = None;
        let mut counts = vec![0; files.len()];
        let mut bytes = 0;
        let mut complete = 0;
        let mut last = None;
        for event in rx {
            let (i, value) = match event {
                Event::Bytes(i, n) => (i, n),
                Event::Done(i) => {
                    complete += 1;
                    (i, files[i].size)
                }
                Event::Failed(reason) => {
                    error.get_or_insert(reason);
                    continue;
                }
            };
            bytes = bytes - counts[i] + value;
            counts[i] = value;
            if complete == files.len()
                || last.is_none_or(|t: Instant| t.elapsed().as_millis() >= 100)
            {
                progress(Transfer {
                    files: complete,
                    total_files: files.len(),
                    bytes,
                    total_bytes,
                    current: files[i].path.clone(),
                });
                last = Some(Instant::now());
            }
        }
        cancel.check()?;
        if let Some(reason) = error {
            return Err(reason.into());
        }
        if complete != files.len() {
            return Err("incomplete download".into());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener};
    fn response_server(replies: Vec<&'static str>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut requests = vec![];
            for response in replies {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut lines = String::new();
                for line in BufReader::new(&stream).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    lines.push_str(&line);
                    lines.push('\n');
                }
                requests.push(lines.to_lowercase());
                stream.write_all(response.as_bytes()).unwrap();
            }
            requests
        });
        (format!("http://{addr}/example"), server)
    }
    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef";
    const PARTIAL: &str = "HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nConnection: close\r\n\r\ndef";
    const BAD: &str = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nbroken";
    #[test]
    fn metadata_retries_transient_errors_but_respects_request_limits() {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let (url, server) = response_server(vec![
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc",
            OK,
        ]);
        assert_eq!(get_bytes(&client, &url, 6).unwrap(), b"abcdef");
        assert_eq!(server.join().unwrap().len(), 3);
        let (url, server) = response_server(vec![
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 15\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        assert!(
            get_bytes(&client, &url, 6)
                .unwrap_err()
                .to_string()
                .contains("15")
        );
        assert_eq!(server.join().unwrap().len(), 1);
        let (url, server) = response_server(vec![OK]);
        assert!(get_bytes(&client, &url, 5).is_err());
        assert_eq!(server.join().unwrap().len(), 1);
    }
    fn example(url: String) -> Artifact {
        Artifact {
            path: "test.jar".into(),
            url,
            size: 6,
            checksum: Checksum::Sha1(crate::hash(b"abcdef")),
        }
    }
    fn run(replies: Vec<&'static str>, seed: &[u8], expected_result: bool) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (url, server) = response_server(replies);
        let file = example(url);
        let path = root.join(&file.path);
        fs::write(&path, "old").unwrap();
        let tmp = root.join(".lolymc-parts");
        fs::create_dir(&tmp).unwrap();
        fs::write(
            tmp.join(format!(
                "{}-{}.part",
                file.checksum.hex(),
                crate::hash(file.path.as_bytes())
            )),
            seed,
        )
        .unwrap();
        let cancel = Cancel::default();
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let queue = Queue {
            root,
            client: &client,
            cancel: &cancel,
            rate: RateLimit {
                bytes_per_second: 0,
                next: Mutex::new(Instant::now()),
            },
        };
        let (tx2, rx) = mpsc::sync_channel(10);
        let result = queue.download(0, &file, &tx2);
        drop(tx2);
        assert_eq!(result.is_ok(), expected_result, "{result:?}");
        assert_eq!(
            rx.into_iter().any(|e| matches!(e, Event::Done(_))),
            expected_result
        );
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            if expected_result { "abcdef" } else { "old" }
        );
        server.join().unwrap()
    }
    #[test]
    fn resumes_after_disconnect_and_verifies_whole_file() {
        let requests = run(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc",
                PARTIAL,
            ],
            b"",
            true,
        );
        assert!(requests[1].contains("range: bytes=3-"));
    }
    #[test]
    fn a_server_ignoring_range_starts_over() {
        assert!(run(vec![OK], b"abc", true)[0].contains("range: bytes=3-"));
    }
    #[test]
    fn stale_partial_data_restarts_after_checksum_failure() {
        let requests = run(vec![PARTIAL, OK], b"old", true);
        assert!(!requests[1].contains("range:"));
    }
    #[test]
    fn failed_retries_preserve_previous_file() {
        run(vec![BAD, BAD, BAD], b"", false);
    }
    #[test]
    fn disk_budget_checks_whole_queue_and_overflow() {
        let mut files = vec![example(String::new()); 2];
        assert_eq!(check_space(&files, 12).unwrap(), 12);
        assert!(
            check_space(&files, 11)
                .unwrap_err()
                .to_string()
                .contains("12 bytes, 11 available")
        );
        files[0].size = u64::MAX;
        assert!(check_space(&files, u64::MAX).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn locked_target_survives_download_and_can_be_retried() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let target = root.join("test.jar");
        fs::write(&target, b"old").unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&target)
            .unwrap();
        let files = [example("https://libraries.minecraft.net/test.jar".into())];
        let parts = root.join(".lolymc-parts");
        fs::create_dir(&parts).unwrap();
        let part = parts.join(format!(
            "{}-{}.part",
            files[0].checksum.hex(),
            crate::hash(b"test.jar")
        ));
        fs::write(&part, b"abcdef").unwrap();
        let client = Client::builder().no_proxy().build().unwrap();
        let cancel = Cancel::default();
        assert!(download(&client, root, &files, 0, &cancel, |_| {}).is_err());
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");
        drop(lock);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        // Reuse the verified part without a network request.
        download(&client, root, &files, 0, &Cancel::default(), |_| {}).unwrap();
        assert_eq!(fs::read(target).unwrap(), b"abcdef");
    }

    #[test]
    fn invalid_or_cancelled_queue_cannot_start() {
        let temp = tempfile::tempdir().unwrap();
        let cancelled = Cancel::default();
        cancelled.request();
        let client = client().unwrap();
        let files = [example("https://libraries.minecraft.net/test".into())];
        assert!(download(&client, temp.path(), &files, 0, &cancelled, |_| panic!()).is_err());
        assert!(!temp.path().join(".lolymc-parts").exists());
        for url in [
            "http://libraries.minecraft.net/x",
            "https://unrelated.invalid/x",
            "https://user@libraries.minecraft.net/x",
            "https://libraries.minecraft.net:8443/x",
        ] {
            assert!(!allowed(&Url::parse(url).unwrap()));
        }
    }
    #[cfg(unix)]
    #[test]
    fn a_local_link_cannot_write_outside_the_installation() {
        let temp = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(external.path(), temp.path().join("libraries")).unwrap();
        assert!(local_path(temp.path(), "libraries/test.jar").is_err());
    }
}
