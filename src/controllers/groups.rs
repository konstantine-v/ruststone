//! Linkshells, cross-world linkshells and PvP teams.

use axum::{
    extract::{Path, Query, State},
    response::Response,
    routing::get,
    Router,
};

use super::{respond, PageQuery, Result};
use crate::lodestone::{
    ids::{CwlsId, LinkshellId, PvpTeamId},
    pages::{
        groups::{Cwls, GroupRequest, Linkshell, PvpTeam},
        search::{CwlsEntry, LinkshellEntry, PvpTeamEntry, Search, SearchQuery},
    },
    Lodestone,
};

/// `GET /api/linkshells?name=&world=|dc=&page=`
async fn search_linkshells(
    State(lodestone): State<Lodestone>,
    Query(q): Query<SearchQuery>,
) -> Result<Response> {
    respond::<Search<LinkshellEntry>>(&lodestone, q).await
}

/// `GET /api/linkshells/{id}?page=` (page of the member list)
async fn linkshell(
    State(lodestone): State<Lodestone>,
    Path(id): Path<LinkshellId>,
    Query(q): Query<PageQuery>,
) -> Result<Response> {
    respond::<Linkshell>(&lodestone, GroupRequest { id, page: q.page }).await
}

/// `GET /api/cwls?name=&dc=&page=`
async fn search_cwls(
    State(lodestone): State<Lodestone>,
    Query(q): Query<SearchQuery>,
) -> Result<Response> {
    respond::<Search<CwlsEntry>>(&lodestone, q).await
}

/// `GET /api/cwls/{id}?page=`
async fn cwls(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CwlsId>,
    Query(q): Query<PageQuery>,
) -> Result<Response> {
    respond::<Cwls>(&lodestone, GroupRequest { id, page: q.page }).await
}

/// `GET /api/pvp_teams?name=&dc=&page=`
async fn search_pvp_teams(
    State(lodestone): State<Lodestone>,
    Query(q): Query<SearchQuery>,
) -> Result<Response> {
    respond::<Search<PvpTeamEntry>>(&lodestone, q).await
}

/// `GET /api/pvp_teams/{id}`
async fn pvp_team(
    State(lodestone): State<Lodestone>,
    Path(id): Path<PvpTeamId>,
) -> Result<Response> {
    respond::<PvpTeam>(&lodestone, id).await
}

pub fn routes() -> Router<Lodestone> {
    Router::new()
        .route("/api/linkshells", get(search_linkshells))
        .route("/api/linkshells/{id}", get(linkshell))
        .route("/api/cwls", get(search_cwls))
        .route("/api/cwls/{id}", get(cwls))
        .route("/api/pvp_teams", get(search_pvp_teams))
        .route("/api/pvp_teams/{id}", get(pvp_team))
}
