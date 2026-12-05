//! `Path` and `Query` extractors that reject bad input with the API's JSON
//! error body (`{"error": "invalid_input", "description": …}`), so clients
//! get the same shape for a 400 as for an upstream error.

use axum::{extract::FromRequestParts, http::request::Parts, http::StatusCode};
use loco_rs::controller::ErrorDetail;
use serde::de::DeserializeOwned;

fn invalid(description: &str) -> loco_rs::Error {
    loco_rs::Error::CustomError(
        StatusCode::BAD_REQUEST,
        ErrorDetail::new("invalid_input", description),
    )
}

/// A validated path parameter (see [`crate::lodestone::ids`]).
#[derive(Debug, Clone, Copy)]
pub struct Path<T>(pub T);

impl<S, T> FromRequestParts<S> for Path<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
{
    type Rejection = loco_rs::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|e| invalid(&e.body_text()))
    }
}

/// A validated query string. Query types deny unknown keys.
#[derive(Debug, Clone, Copy)]
pub struct Query<T>(pub T);

impl<S, T> FromRequestParts<S> for Query<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = loco_rs::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(value)| Self(value))
            .map_err(|e| invalid(&e.body_text()))
    }
}
