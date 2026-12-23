//! The application router, independent of the Workers runtime.

use axum::{
    http::{header, Method, StatusCode},
    middleware,
    response::Response,
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use tower_http::cors::{Any, CorsLayer};

use crate::{
    auth::{require_bearer, Auth},
    controllers,
    error::error_response,
    lodestone::Lodestone,
    mcp,
};

async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "no such route")
}

/// Every route, behind the bearer-token check.
///
/// Layer order matters. MCP tools call the inner router directly, so they are
/// not asked for a token twice. CORS is outermost because browsers send
/// preflight requests without credentials.
pub fn router(lodestone: Lodestone, auth: Auth) -> Router {
    let api = Router::new()
        .route("/_health", get(health))
        .merge(controllers::characters::routes())
        .merge(controllers::free_companies::routes())
        .merge(controllers::groups::routes())
        .fallback(not_found)
        .with_state(lodestone);

    mcp::mount(api)
        .layer(middleware::from_fn_with_state(auth, require_bearer))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::OPTIONS])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
        )
}
