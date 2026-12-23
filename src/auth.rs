//! Bearer-token check in front of every route.

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::error_response;

/// Shorter secrets are treated as a misconfiguration.
pub const MIN_TOKEN_LEN: usize = 32;

/// The accepted token, kept only as a digest.
///
/// Without a usable token every request is refused, so a deployment that is
/// missing its secret is closed, not open.
#[derive(Clone)]
pub struct Auth(Option<Arc<[u8; 32]>>);

impl Auth {
    #[must_use]
    pub fn new(token: Option<&str>) -> Self {
        Self(
            token
                .map(str::trim)
                .filter(|t| t.len() >= MIN_TOKEN_LEN)
                .map(|t| Arc::new(Sha256::digest(t).into())),
        )
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// Rejects requests without `Authorization: Bearer <token>`.
pub async fn require_bearer(State(auth): State<Auth>, req: Request, next: Next) -> Response {
    let Some(expected) = &auth.0 else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "not_configured",
            "API_TOKEN is not set",
        );
    };
    // Comparing digests keeps the comparison independent of token length.
    let ok = bearer(req.headers()).is_some_and(|token| {
        let given: [u8; 32] = Sha256::digest(token).into();
        given.ct_eq(expected.as_ref()).into()
    });
    if ok {
        return next.run(req).await;
    }
    (
        [(header::WWW_AUTHENTICATE, "Bearer")],
        error_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "a valid bearer token is required",
        ),
    )
        .into_response()
}
