use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::error::{error_response, warn};

/// Everything that can go wrong between a validated request and a parsed page.
#[derive(Debug, thiserror::Error)]
pub enum LodestoneError {
    #[error("not found on the Lodestone")]
    NotFound,
    #[error("this data is private on the Lodestone")]
    Private,
    #[error("the Lodestone is rate limiting requests")]
    RateLimited,
    #[error("the Lodestone is under maintenance")]
    Maintenance,
    #[error("the Lodestone did not respond in time")]
    Timeout,
    #[error("the Lodestone answered with {0}")]
    Upstream(StatusCode),
    #[error("could not reach the Lodestone: {0}")]
    Transport(String),
    #[error("could not parse the Lodestone page: {0}")]
    Parse(#[from] ParseError),
}

/// The page came back but did not look like what its selectors expect.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("required field `{0}` is missing")]
    Missing(&'static str),
    #[error("could not serialize: {0}")]
    Serialize(#[from] serde_json::Error),
}

impl LodestoneError {
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Private => StatusCode::FORBIDDEN,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Maintenance => StatusCode::SERVICE_UNAVAILABLE,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::Upstream(_) | Self::Transport(_) => StatusCode::BAD_GATEWAY,
            Self::Parse(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    const fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Private => "private",
            Self::RateLimited => "rate_limited",
            Self::Maintenance => "maintenance",
            Self::Timeout => "upstream_timeout",
            Self::Upstream(_) | Self::Transport(_) => "upstream_error",
            Self::Parse(_) => "parse_error",
        }
    }
}

impl IntoResponse for LodestoneError {
    fn into_response(self) -> Response {
        let status = self.status();
        let message = self.to_string();
        if status.is_server_error() {
            warn(&format!("lodestone request failed: {message}"));
        }
        error_response(status, self.code(), &message)
    }
}
