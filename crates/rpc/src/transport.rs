use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::Error;

pub trait Transport {
    fn post(&self, url: &str, body: &Value) -> Result<Value, Error>;
    /// `Ok(None)` means the server answered 404.
    fn get(&self, url: &str) -> Result<Option<Value>, Error>;
}

impl<T: Transport + ?Sized> Transport for &T {
    fn post(&self, url: &str, body: &Value) -> Result<Value, Error> {
        (**self).post(url, body)
    }
    fn get(&self, url: &str) -> Result<Option<Value>, Error> {
        (**self).get(url)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn post(&self, url: &str, body: &Value) -> Result<Value, Error> {
        (**self).post(url, body)
    }
    fn get(&self, url: &str) -> Result<Option<Value>, Error> {
        (**self).get(url)
    }
}

pub struct HttpTransport {
    agent: ureq::Agent,
    attempts: u32,
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpTransport {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("lever/", env!("CARGO_PKG_VERSION")))
            .build();
        Self { agent, attempts: 5 }
    }

    fn send(
        &self,
        url: &str,
        req: ureq::Request,
        body: Option<&Value>,
    ) -> Result<Option<Value>, Error> {
        let res = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) if body.is_none() => return Ok(None),
            Err(ureq::Error::Status(status, _)) => {
                return Err(Error::Http {
                    status,
                    url: url.to_string(),
                })
            }
            Err(e) => {
                return Err(Error::Network {
                    url: url.to_string(),
                    message: e.to_string(),
                })
            }
        };
        resp.into_json::<Value>()
            .map(Some)
            .map_err(|e| Error::Json {
                url: url.to_string(),
                message: e.to_string(),
            })
    }
}

impl Transport for HttpTransport {
    fn post(&self, url: &str, body: &Value) -> Result<Value, Error> {
        retry(self.attempts, std::thread::sleep, || {
            self.send(url, self.agent.post(url), Some(body))
        })?
        .ok_or_else(|| Error::Http {
            status: 404,
            url: url.to_string(),
        })
    }

    fn get(&self, url: &str) -> Result<Option<Value>, Error> {
        retry(self.attempts, std::thread::sleep, || {
            self.send(url, self.agent.get(url), None)
        })
    }
}

/// Runs `f` until it succeeds, fails for good, or runs out of attempts.
/// Backoff doubles from 500 ms; public Horizon starts returning 429 quickly.
pub(crate) fn retry<T>(
    attempts: u32,
    sleep: impl Fn(Duration),
    mut f: impl FnMut() -> Result<T, Error>,
) -> Result<T, Error> {
    let mut delay = Duration::from_millis(500);
    let mut n = 1;
    loop {
        match f() {
            Err(e) if e.is_transient() && n < attempts => {
                sleep(delay);
                delay *= 2;
                n += 1;
            }
            other => return other,
        }
    }
}

/// Replays recorded responses, or records them when it wraps a live transport.
///
/// Files are named by a hash of the request, so a request that was never
/// recorded fails loudly instead of silently returning nothing.
pub struct FixtureTransport<T = HttpTransport> {
    dir: PathBuf,
    live: Option<T>,
}

impl FixtureTransport<HttpTransport> {
    pub fn replay(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            live: None,
        }
    }
}

impl<T: Transport> FixtureTransport<T> {
    pub fn record(dir: impl Into<PathBuf>, live: T) -> Self {
        Self {
            dir: dir.into(),
            live: Some(live),
        }
    }

    fn path(&self, method: &str, url: &str, body: Option<&Value>) -> PathBuf {
        let mut h = Sha256::new();
        h.update(method);
        h.update("\n");
        h.update(url);
        h.update("\n");
        if let Some(b) = body {
            h.update(b.to_string());
        }
        let digest = h.finalize();
        let name: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        self.dir.join(format!("{name}.json"))
    }

    fn load_or_fetch(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
        fetch: impl FnOnce(&T) -> Result<Option<Value>, Error>,
    ) -> Result<Option<Value>, Error> {
        let path = self.path(method, url, body);
        match &self.live {
            None => {
                let text = std::fs::read_to_string(&path).map_err(|_| {
                    Error::Fixture(format!(
                        "no recorded response for {method} {url} ({})",
                        path.display()
                    ))
                })?;
                let v: Value = serde_json::from_str(&text)
                    .map_err(|e| Error::Fixture(format!("{}: {e}", path.display())))?;
                Ok(match v.get("response") {
                    None | Some(Value::Null) => None,
                    Some(r) => Some(r.clone()),
                })
            }
            Some(live) => {
                let resp = fetch(live)?;
                let record =
                    json!({ "method": method, "url": url, "body": body, "response": resp });
                std::fs::create_dir_all(&self.dir)
                    .and_then(|_| {
                        std::fs::write(&path, serde_json::to_string_pretty(&record).unwrap())
                    })
                    .map_err(|e| Error::Fixture(format!("{}: {e}", path.display())))?;
                Ok(resp)
            }
        }
    }
}

impl<T: Transport> Transport for FixtureTransport<T> {
    fn post(&self, url: &str, body: &Value) -> Result<Value, Error> {
        self.load_or_fetch("POST", url, Some(body), |t| t.post(url, body).map(Some))?
            .ok_or_else(|| Error::Fixture(format!("recorded POST {url} has no response")))
    }

    fn get(&self, url: &str) -> Result<Option<Value>, Error> {
        self.load_or_fetch("GET", url, None, |t| t.get(url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn retry_stops_after_success() {
        let calls = Cell::new(0);
        let slept = Cell::new(0);
        let out = retry(
            5,
            |_| slept.set(slept.get() + 1),
            || {
                calls.set(calls.get() + 1);
                if calls.get() < 3 {
                    Err(Error::Http {
                        status: 429,
                        url: "x".into(),
                    })
                } else {
                    Ok(7)
                }
            },
        );
        assert_eq!(out.unwrap(), 7);
        assert_eq!(calls.get(), 3);
        assert_eq!(slept.get(), 2);
    }

    #[test]
    fn retry_gives_up_after_attempts() {
        let calls = Cell::new(0);
        let out: Result<(), _> = retry(
            3,
            |_| {},
            || {
                calls.set(calls.get() + 1);
                Err(Error::Http {
                    status: 503,
                    url: "x".into(),
                })
            },
        );
        assert!(matches!(out, Err(Error::Http { status: 503, .. })));
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn retry_does_not_repeat_permanent_errors() {
        let calls = Cell::new(0);
        let out: Result<(), _> = retry(
            5,
            |_| {},
            || {
                calls.set(calls.get() + 1);
                Err(Error::Http {
                    status: 400,
                    url: "x".into(),
                })
            },
        );
        assert!(out.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn replay_without_recording_fails_loudly() {
        let t = FixtureTransport::replay(std::env::temp_dir().join("lever-no-such-fixtures"));
        let err = t.get("https://example.invalid/x").unwrap_err();
        assert!(err.to_string().contains("no recorded response"), "{err}");
    }
}
