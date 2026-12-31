use crate::{Result, client};
use lolymc_core::releases::{self, Update};
use std::{io::Read, time::Duration};

const API: &str = "https://api.github.com/repos/BulatRuslanovich/LolyMC/releases/latest";
const LIMIT: u64 = 512 * 1024;

pub fn check(installed: &str) -> Result<Update> {
    let response = client()?
        .get(API)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|_| tr!(update_connection))?;
    match response.status().as_u16() {
        404 => Ok(Update::Unpublished),
        200 => parse(installed, response),
        code => Err(format!("GitHub HTTP {code}").into()),
    }
}

fn parse(installed: &str, reader: impl Read) -> Result<Update> {
    let mut body = Vec::new();
    reader.take(LIMIT + 1).read_to_end(&mut body)?;
    if body.len() as u64 > LIMIT {
        return Err("Release metadata too large".into());
    }
    Ok(releases::compare(installed, &body)?)
}

pub fn open_releases() -> Result<()> {
    open::that_detached("https://github.com/BulatRuslanovich/LolyMC/releases")?;
    Ok(())
}

#[test]
fn rejects_oversized_response() {
    assert!(
        parse("1.0.0", std::io::repeat(b' '))
            .unwrap_err()
            .to_string()
            .contains("too large")
    );
}
