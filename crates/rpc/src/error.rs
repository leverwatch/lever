#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("http {status} from {url}")]
    Http { status: u16, url: String },
    #[error("network error calling {url}: {message}")]
    Network { url: String, message: String },
    #[error("bad json from {url}: {message}")]
    Json { url: String, message: String },
    #[error("rpc error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("xdr: {0}")]
    Xdr(String),
    #[error("invalid address {0}")]
    Address(String),
    #[error("fixture: {0}")]
    Fixture(String),
}

impl Error {
    /// Worth another attempt: rate limits, server errors and dropped connections.
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Http { status, .. } => *status == 429 || *status >= 500,
            Error::Network { .. } => true,
            _ => false,
        }
    }
}
