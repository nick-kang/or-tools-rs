//! HTTPS downloads. `xtask` uses this file too.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Error};

const ATTEMPTS: u32 = 3;
/// Far above the size of an or-tools release, to stop a runaway download.
const MAX_BYTES: u64 = 1 << 30;

/// Downloads `url` into memory.
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder()
        // Trust what the operating system trusts, including company proxies.
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: Agent = Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(30)))
        .build()
        .into();

    let mut attempt = 1;
    loop {
        match try_get(&agent, url) {
            Ok(bytes) => return Ok(bytes),
            // Trying again won't change the server's answer.
            Err(e @ Error::StatusCode(_)) => return Err(format!("cannot download {url}: {e}")),
            Err(e) if attempt == ATTEMPTS => return Err(format!("cannot download {url}: {e}")),
            Err(_) => attempt += 1,
        }
    }
}

fn try_get(agent: &Agent, url: &str) -> Result<Vec<u8>, Error> {
    let mut response = agent.get(url).call()?;
    let body = response.body_mut().with_config().limit(MAX_BYTES);
    body.read_to_vec()
}
