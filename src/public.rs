use needhound::discover::{ASK_HOST, GITHUB_HOST};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotPublic,
    Limited,
    Unavailable,
    Invalid,
}

const TIMEOUT: Duration = Duration::from_secs(10);

pub type Result<T> = std::result::Result<T, Error>;

pub enum Endpoint {
    GitHub,
    Blob,
    Ask,
}

pub fn anonymous() -> impl Fn(Endpoint, &str) -> Result<Vec<u8>> {
    reader(TIMEOUT, |host| format!("https://{host}"))
}

fn reader(
    timeout: Duration,
    address: impl Fn(&str) -> String,
) -> impl Fn(Endpoint, &str) -> Result<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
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
            .get(format!("{}{path}", address(host)))
            .header("Accept", accept)
            .call()
            .map_err(|_| Error::Unavailable)?;
        match response.status().as_u16() {
            200 => response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(|error| match error {
                    ureq::Error::BodyExceedsLimit(_) => Error::Invalid,
                    _ => Error::Unavailable,
                }),
            301 | 307 | 308 | 401 | 404 => Err(Error::NotPublic),
            403 | 429 => Err(Error::Limited),
            _ => Err(Error::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread::JoinHandle,
        time::Instant,
    };

    use super::*;

    /// A service that answers one request. It returns the lines that it received.
    fn service(answer: Vec<u8>, wait: Duration) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let lines = lines.map_while(|line| line.ok().filter(|line| !line.is_empty()));
            let request = lines.collect();
            std::thread::sleep(wait);
            // The reader hangs up early when an answer is too large or too late.
            let _ = stream.write_all(&answer);
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_err(), "A second request came");
            request
        });
        (address, served)
    }

    fn ask(answer: Vec<u8>, wait: Duration) -> (Result<Vec<u8>>, Vec<String>) {
        let (address, served) = service(answer, wait);
        let read = reader(Duration::from_millis(500), |host| {
            assert_eq!(host, "hn.algolia.com");
            address.clone()
        });
        let found = read(Endpoint::Ask, "/api/v1/search?query=webhook%20retries");
        (found, served.join().unwrap())
    }

    fn answer(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let length = body.len();
        let head = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n{headers}\r\n");
        [head.as_bytes(), body].concat()
    }

    #[test]
    fn a_request_names_no_person_and_every_answer_has_limits() {
        let now = Duration::ZERO;
        let (found, request) = ask(answer("200 OK", "", b"{}"), now);
        assert_eq!(found, Ok(b"{}".to_vec()));
        assert_eq!(
            request[0],
            "GET /api/v1/search?query=webhook%20retries HTTP/1.1"
        );
        let mut names = request[1..]
            .iter()
            .map(|line| line.split(':').next().unwrap().to_lowercase())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["accept", "host", "user-agent"]);

        let full = vec![b' '; 64 * 1024];
        assert_eq!(ask(answer("200 OK", "", &full), now).0, Ok(full.clone()));
        let large = [&full[..], b" "].concat();
        assert_eq!(
            ask(answer("200 OK", "", &large), now).0,
            Err(Error::Invalid)
        );
        let elsewhere = "Location: https://elsewhere.invalid/\r\n";
        for (status, headers, error) in [
            ("301 Moved Permanently", elsewhere, Error::NotPublic),
            ("302 Found", elsewhere, Error::Unavailable),
            ("404 Not Found", "", Error::NotPublic),
            ("403 Forbidden", "", Error::Limited),
            (
                "429 Too Many Requests",
                "Retry-After: 60\r\n",
                Error::Limited,
            ),
            ("503 Service Unavailable", "", Error::Unavailable),
        ] {
            assert_eq!(
                ask(answer(status, headers, b"{}"), now).0,
                Err(error),
                "{status}"
            );
        }
        let cut = b"HTTP/1.1 200 OK\r\nContent-Length: 90\r\n\r\n{".to_vec();
        assert_eq!(ask(cut, now).0, Err(Error::Unavailable));
    }

    #[test]
    fn a_slow_answer_is_given_up() {
        let started = Instant::now();
        let slow = ask(answer("200 OK", "", b"{}"), Duration::from_secs(2)).0;
        assert_eq!(slow, Err(Error::Unavailable));
        assert!(started.elapsed() < Duration::from_secs(4));
        assert_eq!(TIMEOUT, Duration::from_secs(10));
    }
}
