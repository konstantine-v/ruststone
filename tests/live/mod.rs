//! Selector drift checks against the real Lodestone. Ignored by default:
//! `cargo test -- --ignored --nocapture`. IDs are discovered through search,
//! so nothing here goes stale.

use std::time::Duration;

use ruststone::{
    lodestone::{
        ids::{PageNo, SearchName},
        pages::{
            achievements::{Achievements, AchievementsRequest},
            character::Character,
            class_jobs::ClassJobs,
            collections::Mounts,
            free_company::{FreeCompany, FreeCompanyMembers, MembersRequest},
            search::{CharacterEntry, FreeCompanyEntry, Search, SearchQuery},
        },
        BoxFuture, Cached, Fetcher, Lodestone, LodestoneError, Page, Reply, Selectors,
    },
    settings::Settings,
};
use serde_json::Value;
use url::Url;

struct Http(reqwest::Client);

impl Fetcher for Http {
    fn get<'a>(
        &'a self,
        url: &'a Url,
        user_agent: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<Reply, LodestoneError>> {
        Box::pin(async move {
            let get = async {
                let res = self
                    .0
                    .get(url.clone())
                    .header("user-agent", user_agent)
                    .timeout(timeout)
                    .send()
                    .await?;
                let status = res.status().as_u16();
                Ok::<_, reqwest::Error>(Reply {
                    status,
                    body: res.text().await?,
                })
            };
            get.await
                .map_err(|e| LodestoneError::Transport(e.to_string()))
        })
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

fn client() -> Lodestone {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Lodestone::new(
        Settings::default(),
        Selectors::load().unwrap(),
        Http(reqwest::Client::new()),
    )
    .unwrap()
}

fn json<P>(page: &Cached<P>) -> Value {
    serde_json::from_str(page.json()).unwrap()
}

fn query(name: &str) -> SearchQuery {
    SearchQuery {
        name: SearchName::try_from(name.to_owned()).unwrap(),
        world: None,
        dc: None,
        page: PageNo::FIRST,
    }
}

async fn fetch<P: Page>(l: &Lodestone, req: P::Request) -> Value {
    let page = l.fetch::<P>(req).await.unwrap();
    let value = json(&page);
    println!(
        "{}: {}",
        P::KIND.as_str(),
        serde_json::to_string_pretty(&value).unwrap()
    );
    value
}

#[tokio::test]
#[ignore = "hits the live Lodestone"]
async fn character_pages_parse() {
    let l = client();
    let found = fetch::<Search<CharacterEntry>>(&l, query("Alpha")).await;
    let id = serde_json::from_value(found["items"][0]["id"].clone()).expect("a search result");

    let character = fetch::<Character>(&l, id).await;
    assert!(character["name"].is_string());
    assert!(character["world"]["data_center"].is_string());
    assert!(
        character["race"].is_string(),
        "race/clan/gender regex drifted"
    );
    assert!(character["active_class_job"]["level"].is_number());
    assert!(
        character["attributes"]["hp"].is_number(),
        "attributes drifted"
    );
    assert!(
        !character["gear"].as_object().unwrap().is_empty(),
        "gearset drifted"
    );

    let jobs = fetch::<ClassJobs>(&l, id).await;
    assert!(jobs["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|j| j["level"].is_number()));

    match l.fetch::<Mounts>(id).await {
        Ok(page) => {
            let mounts = json(&page);
            assert!(mounts["total"].is_number() || mounts["items"].is_array());
        }
        // The Lodestone has no mounts page for characters without mounts.
        Err(LodestoneError::NotFound) => println!("no mounts"),
        Err(e) => panic!("{e}"),
    }

    match l
        .fetch::<Achievements>(AchievementsRequest {
            id,
            page: PageNo::FIRST,
        })
        .await
    {
        Ok(page) => assert!(json(&page)["pagination"]["page"].is_number()),
        Err(LodestoneError::Private) => println!("achievements are private"),
        Err(e) => panic!("{e}"),
    }
}

#[tokio::test]
#[ignore = "hits the live Lodestone"]
async fn free_company_pages_parse() {
    let l = client();
    let found = fetch::<Search<FreeCompanyEntry>>(&l, query("Moogle")).await;
    let id = serde_json::from_value(found["items"][0]["id"].clone()).expect("a search result");

    let fc = fetch::<FreeCompany>(&l, id).await;
    assert!(fc["name"].is_string());
    assert!(fc["world"]["name"].is_string());
    assert!(fc["crest"]["bottom"].is_string() || fc["crest"]["top"].is_string());

    let members = fetch::<FreeCompanyMembers>(
        &l,
        MembersRequest {
            id,
            page: PageNo::FIRST,
        },
    )
    .await;
    assert_ne!(members["items"].as_array().unwrap().len(), 0);
    assert!(
        members["items"][0]["role"]["name"].is_string(),
        "member rank drifted"
    );
}
