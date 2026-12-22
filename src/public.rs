use needhound::discover::{ASK_HOST, GITHUB_HOST};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotPublic,
    Limited,
    Unavailable,
    Invalid,
}

pub type Result<T> = std::result::Result<T, Error>;

pub enum Endpoint {
    GitHub,
    Blob,
    Ask,
}

pub fn anonymous() -> impl Fn(Endpoint, &str) -> Result<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("NeedHound")
        .build()
        .new_agent();
    move |endpoint, path| {
        let (host, accept, limit) = match endpoint {
            Endpoint::GitHub => (GITHUB_HOST, "application/vnd.github+json", 512 * 1024),
            Endpoint::Blob => (
                GITHUB_HOST,
                "application/vnd.github.raw+json",
                crate::summary::LIMIT,
            ),
            Endpoint::Ask => (ASK_HOST, "application/json", 64 * 1024),
        };
        if !path.starts_with('/') {
            return Err(Error::Invalid);
        }
        let mut response = agent
            .get(format!("https://{host}{path}"))
            .header("Accept", accept)
            .call()
            .map_err(|_| Error::Unavailable)?;
        match response.status().as_u16() {
            200 => response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(|_| Error::Unavailable),
            301 | 307 | 308 | 401 | 404 => Err(Error::NotPublic),
            403 | 429 => Err(Error::Limited),
            _ => Err(Error::Unavailable),
        }
    }
}
