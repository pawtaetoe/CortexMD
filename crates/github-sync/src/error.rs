use crate::api::NetworkError;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("github.db: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("github.db holds unreadable data: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error(transparent)]
    Api(#[from] ApiError),
    // An issue, project, field, option or op the mirror doesn't hold.
    #[error("{0} isn't in the GitHub mirror")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    // The caller's `base_updated_at` is older than the mirror's: re-read and resubmit.
    #[error("the issue changed since it was read; it was updated at {current}")]
    Stale { current: String },
    #[error("no GitHub token is set")]
    NoToken,
}

// How GitHub answered a request that didn't succeed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    #[error(transparent)]
    Network(#[from] NetworkError),
    #[error("GitHub answered {status}")]
    Server { status: u16 },
    // GraphQL gave up on its side; the change may still have been made.
    #[error("GitHub couldn't finish the request")]
    Unfinished,
    // Unix seconds when requests may start again.
    #[error("GitHub's rate limit holds requests until {until}")]
    RateLimited { until: i64 },
    #[error("GitHub refused the token")]
    Unauthorized,
    #[error("GitHub refused the request ({status}): {message}")]
    Refused { status: u16, message: String },
    #[error("GitHub's answer wasn't understood: {0}")]
    Invalid(String),
}

impl ApiError {
    // Worth sending again later: GitHub may not have acted, or acted and the answer was lost.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Network(_)
                | Self::Server { .. }
                | Self::Unfinished
                | Self::RateLimited { .. }
                | Self::Invalid(_),
        )
    }
}
