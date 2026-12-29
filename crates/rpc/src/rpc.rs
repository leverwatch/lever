use serde::Deserialize;
use serde_json::{json, Value};
use stellar_xdr::{LedgerEntryData, LedgerKey, Limits, ReadXdr, WriteXdr};

use crate::{Error, Transport};

/// Documented limit for getLedgerEntries.
pub const MAX_KEYS_PER_REQUEST: usize = 200;

#[derive(Debug, Clone)]
pub struct Entry {
    pub key: LedgerKey,
    pub data: LedgerEntryData,
    pub last_modified_ledger: u32,
    pub live_until_ledger: Option<u32>,
}

pub struct Rpc<T> {
    url: String,
    transport: T,
}

#[derive(Deserialize)]
struct RawEntry {
    key: String,
    xdr: String,
    #[serde(rename = "lastModifiedLedgerSeq")]
    last_modified: u32,
    #[serde(rename = "liveUntilLedgerSeq")]
    live_until: Option<u32>,
}

impl<T: Transport> Rpc<T> {
    pub fn new(url: impl Into<String>, transport: T) -> Self {
        Self {
            url: url.into(),
            transport,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The transport already retries HTTP failures; a full simulation queue comes back as an
    /// RPC error with HTTP 200, so it is retried here.
    fn call(&self, method: &str, params: Value) -> Result<Value, Error> {
        let mut delay = std::time::Duration::from_millis(500);
        for _ in 0..4 {
            match self.call_once(method, params.clone()) {
                Err(e) if e.is_queue_full() => {
                    std::thread::sleep(delay);
                    delay *= 2;
                }
                other => return other,
            }
        }
        self.call_once(method, params)
    }

    fn call_once(&self, method: &str, params: Value) -> Result<Value, Error> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let resp = self.transport.post(&self.url, &body)?;
        if let Some(err) = resp.get("error") {
            return Err(Error::Rpc {
                code: err.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
        }
        resp.get("result").cloned().ok_or_else(|| Error::Json {
            url: self.url.clone(),
            message: format!("{method}: response has neither result nor error"),
        })
    }

    /// Oldest and latest ledger the server still holds events and transactions for.
    pub fn ledger_range(&self) -> Result<(u32, u32), Error> {
        let r = self.call("getHealth", json!({}))?;
        let get = |k: &str| {
            r.get(k)
                .and_then(Value::as_u64)
                .map(|x| x as u32)
                .ok_or_else(|| Error::Json {
                    url: self.url.clone(),
                    message: format!("getHealth: no {k}"),
                })
        };
        Ok((get("oldestLedger")?, get("latestLedger")?))
    }

    pub fn latest_ledger(&self) -> Result<u32, Error> {
        let r = self.call("getLatestLedger", json!({}))?;
        r.get("sequence")
            .and_then(Value::as_u64)
            .map(|s| s as u32)
            .ok_or_else(|| Error::Json {
                url: self.url.clone(),
                message: "no sequence".into(),
            })
    }

    /// Fetches entries in batches of [`MAX_KEYS_PER_REQUEST`]. Keys with no
    /// live entry (never created, or archived) are simply absent from the result.
    pub fn ledger_entries(&self, keys: &[LedgerKey]) -> Result<Vec<Entry>, Error> {
        let mut out = Vec::new();
        for chunk in keys.chunks(MAX_KEYS_PER_REQUEST) {
            let encoded = chunk
                .iter()
                .map(|k| k.to_xdr_base64(Limits::none()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| Error::Xdr(e.to_string()))?;
            let r = self.call("getLedgerEntries", json!({ "keys": encoded }))?;
            let raw: Vec<RawEntry> = match r.get("entries") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => serde_json::from_value(v.clone()).map_err(|e| Error::Json {
                    url: self.url.clone(),
                    message: e.to_string(),
                })?,
            };
            for e in raw {
                out.push(Entry {
                    key: LedgerKey::from_xdr_base64(&e.key, Limits::none())
                        .map_err(|err| Error::Xdr(err.to_string()))?,
                    data: LedgerEntryData::from_xdr_base64(&e.xdr, Limits::none())
                        .map_err(|err| Error::Xdr(err.to_string()))?,
                    last_modified_ledger: e.last_modified,
                    live_until_ledger: e.live_until,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use std::cell::RefCell;
    use stellar_xdr::ConfigSettingId;

    struct Counting {
        batches: RefCell<Vec<usize>>,
        reply: Value,
    }

    impl Transport for Counting {
        fn post(&self, _url: &str, body: &Value) -> Result<Value, Error> {
            let n = body["params"]["keys"].as_array().map_or(0, Vec::len);
            self.batches.borrow_mut().push(n);
            Ok(self.reply.clone())
        }
        fn get(&self, _url: &str) -> Result<Option<Value>, Error> {
            unreachable!()
        }
    }

    #[test]
    fn splits_keys_into_documented_batches() {
        let t = Counting {
            batches: RefCell::new(vec![]),
            reply: json!({"result": {"entries": null}}),
        };
        let rpc = Rpc::new("http://rpc", &t);
        let keys = vec![keys::config_setting(ConfigSettingId::FrozenLedgerKeys); 450];
        assert!(rpc.ledger_entries(&keys).unwrap().is_empty());
        assert_eq!(*t.batches.borrow(), vec![200, 200, 50]);
    }

    #[test]
    fn no_request_for_no_keys() {
        let t = Counting {
            batches: RefCell::new(vec![]),
            reply: json!({}),
        };
        Rpc::new("http://rpc", &t).ledger_entries(&[]).unwrap();
        assert!(t.batches.borrow().is_empty());
    }

    #[test]
    fn surfaces_rpc_errors() {
        let t = Counting {
            batches: RefCell::new(vec![]),
            reply: json!({"error": {"code": -32602, "message": "bad keys"}}),
        };
        let err = Rpc::new("http://rpc", &t).latest_ledger().unwrap_err();
        assert!(matches!(err, Error::Rpc { code: -32602, .. }), "{err}");
    }
}

/// What simulateTransaction reported for a single host function call.
#[derive(Debug, Clone)]
pub struct Simulation {
    /// SorobanAuthorizationEntry values the call needs, as base64 XDR.
    pub auth: Vec<String>,
    /// Return value as base64 XDR when the call succeeded.
    pub result: Option<String>,
    /// The host's error text when it did not.
    pub error: Option<String>,
    pub latest_ledger: u32,
    /// Ledger entries the call would create, change or delete, as base64 XDR.
    pub state_changes: Vec<StateChange>,
    /// Diagnostic events of the simulated call, as base64 XDR.
    pub events: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StateChange {
    pub key: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl<T: Transport> Rpc<T> {
    /// Runs a transaction against current ledger state without submitting it.
    /// Nothing is signed and nothing changes on chain.
    pub fn simulate(&self, envelope_b64: &str) -> Result<Simulation, Error> {
        self.run(json!({ "transaction": envelope_b64 }))
    }

    /// The same, also recording authorizations asked for deeper inside the call. Needed when
    /// one call makes others, such as a batch.
    pub fn simulate_nested(&self, envelope_b64: &str) -> Result<Simulation, Error> {
        self.run(json!({ "transaction": envelope_b64, "authMode": "record_allow_nonroot" }))
    }

    fn run(&self, params: Value) -> Result<Simulation, Error> {
        let r = self.call("simulateTransaction", params)?;
        let first = r.get("results").and_then(|x| x.get(0));
        Ok(Simulation {
            auth: first
                .and_then(|x| x.get("auth"))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            result: first
                .and_then(|x| x.get("xdr"))
                .and_then(Value::as_str)
                .map(str::to_string),
            error: r.get("error").and_then(Value::as_str).map(str::to_string),
            latest_ledger: r.get("latestLedger").and_then(Value::as_u64).unwrap_or(0) as u32,
            events: r
                .get("events")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            state_changes: r
                .get("stateChanges")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|c| StateChange {
                            key: c["key"].as_str().unwrap_or_default().to_string(),
                            before: c["before"].as_str().map(str::to_string),
                            after: c["after"].as_str().map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Close time of the newest ledger, in seconds since 1970.
    pub fn latest_close_time(&self) -> Result<u64, Error> {
        let r = self.call("getLatestLedger", json!({}))?;
        r.get("closeTime")
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or(v.as_u64()))
            .ok_or_else(|| Error::Json {
                url: self.url.clone(),
                message: "no closeTime".into(),
            })
    }
}

/// One event from getEvents. Topics and value stay base64 XDR for the caller to decode.
#[derive(Debug, Clone, Deserialize)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub ledger: u32,
    #[serde(rename = "contractId", default)]
    pub contract: String,
    #[serde(rename = "txHash", default)]
    pub tx_hash: String,
    #[serde(rename = "topic", default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub value: String,
    pub id: String,
}

#[derive(Debug, Clone)]
pub struct EventPage {
    pub events: Vec<Event>,
    pub cursor: Option<String>,
    pub latest_ledger: u32,
    /// Oldest ledger this RPC still holds events for.
    pub oldest_ledger: Option<u32>,
}

/// `executable_update` as an ScVal symbol, the first topic of every code replacement event.
pub const EXECUTABLE_UPDATE_TOPIC: &str = "AAAADwAAABFleGVjdXRhYmxlX3VwZGF0ZQAAAA==";

impl<T: Transport> Rpc<T> {
    /// Code replacement events of every contract. Public RPCs refuse an unfiltered system
    /// event query, so this one filters on the event's first topic.
    pub fn upgrade_events(
        &self,
        start_ledger: Option<u32>,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<EventPage, Error> {
        let filters = json!([{ "type": "system", "topics": [[EXECUTABLE_UPDATE_TOPIC, "**"]] }]);
        let mut params = json!({ "filters": filters, "pagination": { "limit": limit } });
        match cursor {
            Some(c) => params["pagination"]["cursor"] = json!(c),
            None => params["startLedger"] = json!(start_ledger.unwrap_or(0)),
        }
        let r = self.call("getEvents", params)?;
        let events: Vec<Event> =
            serde_json::from_value(r.get("events").cloned().unwrap_or(json!([]))).map_err(|e| {
                Error::Json {
                    url: self.url.clone(),
                    message: e.to_string(),
                }
            })?;
        Ok(EventPage {
            events,
            cursor: r.get("cursor").and_then(Value::as_str).map(str::to_string),
            latest_ledger: r.get("latestLedger").and_then(Value::as_u64).unwrap_or(0) as u32,
            oldest_ledger: r
                .get("oldestLedger")
                .and_then(Value::as_u64)
                .map(|l| l as u32),
        })
    }

    /// System events (contract code replacements) for up to 25 contracts,
    /// starting at `start_ledger`, or after `cursor` to continue a page.
    pub fn system_events(
        &self,
        contracts: &[String],
        start_ledger: Option<u32>,
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<EventPage, Error> {
        // the RPC accepts at most 5 filters of at most 5 contract IDs each
        let filters: Vec<Value> = contracts
            .chunks(5)
            .take(5)
            .map(|c| json!({ "type": "system", "contractIds": c }))
            .collect();
        let mut params = json!({ "filters": filters, "pagination": { "limit": limit } });
        match cursor {
            Some(c) => params["pagination"]["cursor"] = json!(c),
            None => params["startLedger"] = json!(start_ledger.unwrap_or(0)),
        }
        let r = self.call("getEvents", params)?;
        let events: Vec<Event> =
            serde_json::from_value(r.get("events").cloned().unwrap_or(json!([]))).map_err(|e| {
                Error::Json {
                    url: self.url.clone(),
                    message: e.to_string(),
                }
            })?;
        Ok(EventPage {
            events,
            cursor: r.get("cursor").and_then(Value::as_str).map(str::to_string),
            latest_ledger: r.get("latestLedger").and_then(Value::as_u64).unwrap_or(0) as u32,
            oldest_ledger: r
                .get("oldestLedger")
                .and_then(Value::as_u64)
                .map(|l| l as u32),
        })
    }
}
