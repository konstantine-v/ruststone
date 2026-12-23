use axum::{
    extract::{Path, Query, State},
    response::Response,
    routing::get,
    Router,
};
use serde::{Deserialize, Serialize};

use super::{cached_json, include, respond, Included, PageQuery, Result};
use crate::lodestone::{
    ids::{CommaList, FreeCompanyId, PageNo},
    pages::{
        free_company::{FreeCompany, FreeCompanyMembers, MembersRequest},
        search::{FreeCompanyEntry, Search, SearchQuery},
    },
    Cached, Lodestone, Page,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Members,
}

#[derive(Debug, Deserialize)]
pub struct ShowQuery {
    #[serde(default)]
    pub include: CommaList<Section>,
}

#[derive(Serialize)]
struct FreeCompanyResponse {
    free_company: Cached<FreeCompany>,
    #[serde(skip_serializing_if = "Included::is_not_requested")]
    members: Included<Cached<FreeCompanyMembers>>,
}

/// `GET /api/free_companies?name=&world=|dc=&page=`
async fn search(
    State(lodestone): State<Lodestone>,
    Query(q): Query<SearchQuery>,
) -> Result<Response> {
    respond::<Search<FreeCompanyEntry>>(&lodestone, q).await
}

/// `GET /api/free_companies/{id}?include=members` (members: first page).
async fn show(
    State(lodestone): State<Lodestone>,
    Path(id): Path<FreeCompanyId>,
    Query(q): Query<ShowQuery>,
) -> Result<Response> {
    let wants_members = q.include.contains(&Section::Members);
    let (free_company, members) = tokio::try_join!(
        lodestone.fetch::<FreeCompany>(id),
        include(
            wants_members,
            lodestone.fetch::<FreeCompanyMembers>(MembersRequest {
                id,
                page: PageNo::FIRST
            }),
        ),
    )?;

    let mut max_age = lodestone.ttl(FreeCompany::KIND);
    if wants_members {
        max_age = max_age.min(lodestone.ttl(FreeCompanyMembers::KIND));
    }
    Ok(cached_json(
        max_age,
        FreeCompanyResponse {
            free_company,
            members,
        },
    ))
}

/// `GET /api/free_companies/{id}/members?page=`
async fn members(
    State(lodestone): State<Lodestone>,
    Path(id): Path<FreeCompanyId>,
    Query(q): Query<PageQuery>,
) -> Result<Response> {
    respond::<FreeCompanyMembers>(&lodestone, MembersRequest { id, page: q.page }).await
}

pub fn routes() -> Router<Lodestone> {
    Router::new()
        .route("/api/free_companies", get(search))
        .route("/api/free_companies/{id}", get(show))
        .route("/api/free_companies/{id}/members", get(members))
}
