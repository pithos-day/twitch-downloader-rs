use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// HTTP リクエストの失敗。`url` にクエリ文字列は含めない (トークンが入ることがあるため)。
    #[error("request to {url} failed: {source}")]
    Http {
        url: String,
        #[source]
        source: Box<ureq::Error>,
    },

    #[error(transparent)]
    Io(#[from] io::Error),

    #[error("unexpected response from {endpoint}: {message}")]
    UnexpectedResponse {
        endpoint: &'static str,
        message: String,
    },

    #[error("not a Twitch VOD URL or ID: {0:?}")]
    InvalidVodUrl(String),

    #[error("invalid duration: {0:?}")]
    InvalidDuration(String),

    #[error("clip range {start}..{end} s is outside the VOD (0..{vod_duration} s)")]
    InvalidClipRange {
        start: u32,
        end: u32,
        vod_duration: u32,
    },

    #[error("invalid playlist: {0}")]
    InvalidPlaylist(String),
}

impl Error {
    pub(crate) fn unexpected(endpoint: &'static str, message: impl Into<String>) -> Self {
        Self::UnexpectedResponse {
            endpoint,
            message: message.into(),
        }
    }
}
