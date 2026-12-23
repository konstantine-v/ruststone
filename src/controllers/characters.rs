use std::future::Future;

use axum::{
    extract::{Path, Query, State},
    response::Response,
    routing::get,
    Router,
};
use serde::{Deserialize, Serialize};

use super::{cached_json, include, respond, Included, PageQuery, Result};
use crate::lodestone::{
    ids::{CharacterId, CommaList, PageNo},
    pages::{
        achievements::{Achievements, AchievementsRequest},
        character::Character,
        class_jobs::ClassJobs,
        collections::{Collection, Minions, Mounts},
        search::{CharacterEntry, Search, SearchQuery},
    },
    Cached, Lodestone, LodestoneError, Page,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    ClassJobs,
    Achievements,
    Mounts,
    Minions,
}

#[derive(Debug, Deserialize)]
pub struct ShowQuery {
    #[serde(default)]
    pub include: CommaList<Section>,
}

#[derive(Serialize)]
struct CharacterResponse {
    character: Cached<Character>,
    #[serde(skip_serializing_if = "Included::is_not_requested")]
    class_jobs: Included<Cached<ClassJobs>>,
    #[serde(skip_serializing_if = "Included::is_not_requested")]
    achievements: Included<Cached<Achievements>>,
    #[serde(skip_serializing_if = "Included::is_not_requested")]
    mounts: Included<Cached<Mounts>>,
    #[serde(skip_serializing_if = "Included::is_not_requested")]
    minions: Included<Cached<Minions>>,
}

/// Replaces a 404 with `empty`. The Lodestone has no mount or minion page for
/// a character that owns none. A character that does not exist still fails,
/// because its profile is fetched alongside.
async fn or_empty<P: Page>(
    fetch: impl Future<Output = Result<Cached<P>>>,
    empty: P,
) -> Result<Cached<P>> {
    match fetch.await {
        Err(LodestoneError::NotFound) => Ok(Cached::of(&empty)?),
        result => result,
    }
}

/// `GET /api/characters?name=&world=|dc=&page=`
async fn search(
    State(lodestone): State<Lodestone>,
    Query(q): Query<SearchQuery>,
) -> Result<Response> {
    respond::<Search<CharacterEntry>>(&lodestone, q).await
}

/// `GET /api/characters/{id}?include=class_jobs,achievements,mounts,minions`
///
/// Included sections are fetched concurrently with the profile.
async fn show(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CharacterId>,
    Query(q): Query<ShowQuery>,
) -> Result<Response> {
    let wants = |s| q.include.contains(&s);
    let (character, class_jobs, achievements, mounts, minions) = tokio::try_join!(
        lodestone.fetch::<Character>(id),
        include(wants(Section::ClassJobs), lodestone.fetch::<ClassJobs>(id)),
        include(
            wants(Section::Achievements),
            lodestone.fetch::<Achievements>(AchievementsRequest {
                id,
                page: PageNo::FIRST
            }),
        ),
        include(
            wants(Section::Mounts),
            or_empty(lodestone.fetch(id), Mounts(Collection::empty())),
        ),
        include(
            wants(Section::Minions),
            or_empty(lodestone.fetch(id), Minions(Collection::empty())),
        ),
    )?;

    let max_age = q
        .include
        .0
        .iter()
        .map(|s| match s {
            Section::ClassJobs => ClassJobs::KIND,
            Section::Achievements => Achievements::KIND,
            Section::Mounts => Mounts::KIND,
            Section::Minions => Minions::KIND,
        })
        .map(|kind| lodestone.ttl(kind))
        .fold(lodestone.ttl(Character::KIND), std::cmp::min);

    Ok(cached_json(
        max_age,
        CharacterResponse {
            character,
            class_jobs,
            achievements,
            mounts,
            minions,
        },
    ))
}

/// `GET /api/characters/{id}/class_jobs`
async fn class_jobs(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CharacterId>,
) -> Result<Response> {
    respond::<ClassJobs>(&lodestone, id).await
}

/// `GET /api/characters/{id}/achievements?page=`
async fn achievements(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CharacterId>,
    Query(q): Query<PageQuery>,
) -> Result<Response> {
    respond::<Achievements>(&lodestone, AchievementsRequest { id, page: q.page }).await
}

/// `GET /api/characters/{id}/mounts`
async fn mounts(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CharacterId>,
) -> Result<Response> {
    respond::<Mounts>(&lodestone, id).await
}

/// `GET /api/characters/{id}/minions`
async fn minions(
    State(lodestone): State<Lodestone>,
    Path(id): Path<CharacterId>,
) -> Result<Response> {
    respond::<Minions>(&lodestone, id).await
}

pub fn routes() -> Router<Lodestone> {
    Router::new()
        .route("/api/characters", get(search))
        .route("/api/characters/{id}", get(show))
        .route("/api/characters/{id}/class_jobs", get(class_jobs))
        .route("/api/characters/{id}/achievements", get(achievements))
        .route("/api/characters/{id}/mounts", get(mounts))
        .route("/api/characters/{id}/minions", get(minions))
}
