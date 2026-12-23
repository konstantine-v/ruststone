use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderMap, Method, Request},
    Router,
};
use ruststone::{
    app::router,
    auth::Auth,
    lodestone::{Lodestone, Selectors},
    settings::Settings,
};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::fixtures::Upstream;

const TOKEN: &str = "test-token-0123456789-0123456789-0123456789";

struct Res {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Res {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }
}

struct Client(Router);

impl Client {
    fn with_auth(upstream: &Upstream, auth: Auth) -> Self {
        let selectors = Selectors::load().unwrap();
        let lodestone = Lodestone::new(Settings::default(), selectors, upstream.clone()).unwrap();
        Self(router(lodestone, auth))
    }

    fn new(upstream: &Upstream) -> Self {
        Self::with_auth(upstream, Auth::new(Some(TOKEN)))
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.0.clone().oneshot(req).await.unwrap();
        let (parts, body) = res.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        Res {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    async fn request(
        &self,
        method: Method,
        uri: &str,
        authorization: Option<&str>,
        body: Body,
    ) -> Res {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(value) = authorization {
            req = req.header(header::AUTHORIZATION, value);
        }
        self.send(req.body(body).unwrap()).await
    }

    async fn get(&self, uri: &str) -> Res {
        let auth = format!("Bearer {TOKEN}");
        self.request(Method::GET, uri, Some(&auth), Body::empty())
            .await
    }

    async fn rpc(&self, body: Value) -> Res {
        let auth = format!("Bearer {TOKEN}");
        self.request(Method::POST, "/mcp", Some(&auth), body.to_string().into())
            .await
    }
}

#[tokio::test]
async fn every_route_requires_the_token() {
    let upstream = Upstream::default();
    let client = Client::new(&upstream);
    let wrong = format!("Bearer {TOKEN}x");
    let basic = format!("Basic {TOKEN}");
    for (method, uri) in [
        (Method::GET, "/api/characters/1"),
        (Method::GET, "/api/characters?name=x"),
        (Method::GET, "/_health"),
        (Method::GET, "/nope"),
        (Method::POST, "/mcp"),
        (Method::OPTIONS, "/api/characters/1"),
    ] {
        for auth in [
            None,
            Some(""),
            Some("Bearer"),
            Some("Bearer "),
            Some(TOKEN),
            Some(wrong.as_str()),
            Some(basic.as_str()),
        ] {
            let res = client
                .request(method.clone(), uri, auth, Body::empty())
                .await;
            if method == Method::OPTIONS {
                // Answered by the CORS layer; carries no data.
                assert_eq!(res.body, "");
                continue;
            }
            assert_eq!(res.status, 401, "{method} {uri} {auth:?}");
            assert_eq!(res.json()["error"], "unauthorized");
            assert_eq!(res.header("www-authenticate"), "Bearer");
            assert_eq!(res.header("access-control-allow-origin"), "*");
        }
    }
    assert!(upstream.hits().is_empty());

    let lowercase = format!("bearer {TOKEN}");
    let res = client
        .request(Method::GET, "/_health", Some(&lowercase), Body::empty())
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(client.get("/nope").await.status, 404);
}

#[tokio::test]
async fn a_missing_or_short_token_locks_the_api() {
    let upstream = Upstream::default();
    for token in [None, Some(""), Some("short")] {
        let client = Client::with_auth(&upstream, Auth::new(token));
        let auth = format!("Bearer {}", token.unwrap_or_default());
        for auth in [None, Some(auth.as_str())] {
            let res = client
                .request(Method::GET, "/api/characters/1", auth, Body::empty())
                .await;
            assert_eq!(res.status, 503);
        }
    }
    assert!(upstream.hits().is_empty());
}

#[tokio::test]
async fn character_profile_is_parsed_and_typed() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    let res = request.get("/api/characters/1").await;
    assert_eq!(res.status, 200, "{}", res.body);
    let body: Value = res.json();
    let c = &body["character"];
    assert_eq!(c["id"], 1);
    assert_eq!(c["name"], "Test Character");
    assert_eq!(c["title"], "The Tester");
    // `&nbsp;` does not match the inner-HTML regex; the text fallback does.
    assert_eq!(
        c["world"],
        json!({ "name": "Gilgamesh", "data_center": "Aether" })
    );
    assert_eq!(c["race"], "Au Ra");
    assert_eq!(c["tribe"], "Raen");
    assert_eq!(c["gender"], "female");
    assert_eq!(c["free_company"]["id"], 9_229_142_273_877_347_144_u64);
    assert_eq!(c["free_company"]["name"], "Test & Co");
    assert_eq!(c["bio"], "Hello\nWorld");
    assert!(
        body.get("class_jobs").is_none(),
        "sections are absent unless included"
    );
    assert_eq!(upstream.count("/lodestone/character/1/"), 1);
}

#[tokio::test]
async fn repeated_requests_are_served_from_cache() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    for _ in 0..3 {
        let res = request.get("/api/characters/1").await;
        assert_eq!(res.status, 200);
        assert_eq!(res.header("cache-control"), "private, max-age=1800");
    }
    assert_eq!(upstream.hits().len(), 1);
}

#[tokio::test]
async fn includes_are_fetched_and_private_sections_are_null() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    let res = request
        .get("/api/characters/1?include=class_jobs,mounts")
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let body: Value = res.json();
    let paladin = &body["class_jobs"]["jobs"][0];
    assert_eq!(paladin["job"], "paladin");
    assert_eq!(paladin["level"], 90);
    assert_eq!(paladin["exp"], json!({ "current": 1234, "max": 5000 }));
    assert_eq!(body["mounts"]["total"], 2);
    assert_eq!(body["mounts"]["items"][1]["name"], "Magitek Armor");
    // Cache-Control is the shortest TTL of what was included.
    assert_eq!(res.header("cache-control"), "private, max-age=1800");

    let res = request.get("/api/characters/3?include=class_jobs").await;
    assert_eq!(res.status, 200);
    let body: Value = res.json();
    assert!(body["class_jobs"].is_null());
    assert_eq!(body["character"]["name"], "Test Character");

    let mount = upstream
        .hits()
        .into_iter()
        .find(|h| {
            h.path_and_query
                .starts_with("/lodestone/character/1/mount/")
        })
        .expect("mount page fetched");
    assert!(
        mount.user_agent.contains("iPhone"),
        "mounts need the mobile UA"
    );
}

#[tokio::test]
async fn upstream_errors_map_to_statuses() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    let res = request.get("/api/characters/2").await;
    assert_eq!(res.status, 404);
    assert_eq!(res.json()["error"], "not_found");

    let res = request.get("/api/characters/3/class_jobs").await;
    assert_eq!(res.status, 403);
    assert_eq!(res.json()["error"], "private");

    let res = request.get("/api/characters/4").await;
    assert_eq!(res.status, 503);
    assert_eq!(res.json()["error"], "maintenance");
}

#[tokio::test]
async fn invalid_input_is_rejected_before_any_upstream_call() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    for uri in [
        "/api/characters/abc",
        "/api/characters/1/achievements?page=0",
        "/api/characters/1?include=bogus",
        "/api/characters?name=",
        "/api/characters?name=x&world=Gil%26x%3D1",
        "/api/cwls/not-a-hash",
        "/api/pvp_teams/..%2F..%2Fetc",
    ] {
        let res = request.get(uri).await;
        assert_eq!(res.status, 400, "{uri}: {}", res.body);
    }
    assert!(upstream.hits().is_empty());
}

#[tokio::test]
async fn search_encodes_query_and_paginates() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    let res = request
        .get("/api/characters?name=Y%27shtola%20Rhul&dc=Aether")
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let body: Value = res.json();
    assert_eq!(body["items"][0]["id"], 1);
    assert_eq!(body["items"][0]["world"]["name"], "Gilgamesh");
    assert_eq!(
        body["pagination"],
        json!({ "page": 1, "total_pages": 3, "next": 2, "prev": null })
    );
    assert_eq!(res.header("cache-control"), "private, max-age=300");
    assert_eq!(
        upstream.hits()[0].path_and_query,
        "/lodestone/character/?q=Y%27shtola+Rhul&worldname=_dc_Aether&page=1"
    );
}

#[tokio::test]
async fn mcp_lists_tools_and_calls_them_through_the_api() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    let rpc = |body| request.rpc(body);

    let init = rpc(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18" }
    }))
    .await;
    assert_eq!(init.status, 200);
    assert_eq!(init.json()["result"]["protocolVersion"], "2025-06-18");

    let note = rpc(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    assert_eq!(note.status, 202);

    let list: Value = rpc(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .await
        .json();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "get_character"));

    let call: Value = rpc(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": { "name": "get_character", "arguments": { "id": "1" } }
    }))
    .await
    .json();
    assert_eq!(call["result"]["isError"], false, "{call}");
    let text = call["result"]["content"][0]["text"].as_str().unwrap();
    let profile: Value = serde_json::from_str(text).unwrap();
    assert_eq!(profile["character"]["name"], "Test Character");

    // API validation surfaces as a tool error, not a protocol error.
    let bad: Value = rpc(json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": { "name": "get_character", "arguments": { "id": "../x" } }
    }))
    .await
    .json();
    assert_eq!(bad["result"]["isError"], true);

    let unknown: Value = rpc(json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": { "name": "nope" }
    }))
    .await
    .json();
    assert_eq!(unknown["error"]["code"], -32602);
    assert_eq!(upstream.count("/lodestone/character/1/"), 1);
}

#[tokio::test]
async fn gear_is_read_from_lazy_loaded_tooltips() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    for _ in 0..2 {
        let res = request.get("/api/characters/5").await;
        assert_eq!(res.status, 200, "{}", res.body);
        // Slot 13's tooltip is a 404, so it is left out.
        assert_eq!(
            res.json()["character"]["gear"],
            json!({
                "main_hand": {
                    "name": "Fomalhaut",
                    "db_id": "da7ba7b94cd",
                    "item_level": 430,
                    "glamour": { "name": "Mighty Thundershower", "db_id": "c4b059e842e" },
                    "dye": null,
                    "dye_2": null,
                    "materia": [],
                    "crafter": null,
                    "class_list": "MCH",
                },
                "body": {
                    "name": "Tester's Coat",
                    "db_id": null,
                    "item_level": 710,
                    "glamour": null,
                    "dye": null,
                    "dye_2": "Wine Red",
                    "materia": ["Savage Might Materia XII", "Savage Aim Materia X"],
                    "crafter": "Crafty Tester",
                    "class_list": null,
                },
            })
        );
        assert!(res.json()["character"].get("slots").is_none());
    }
    // The page, three tooltips and one retry; the second request is a cache hit.
    assert_eq!(upstream.hits().len(), 5);
}

#[tokio::test]
async fn a_persistently_limited_tooltip_fails_the_request_and_is_not_cached() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    // Four attempts per request.
    for _ in 0..2 {
        assert_eq!(request.get("/api/characters/6").await.status, 429);
    }
    assert_eq!(
        upstream.count("/lodestone/character/6/equipment/tooltip/3"),
        8
    );
}

#[tokio::test]
async fn missing_mounts_and_minions_are_empty_when_included() {
    let upstream = Upstream::default();
    let request = Client::new(&upstream);
    // Character 3 exists, but its mount and minion pages are 404.
    let res = request
        .get("/api/characters/3?include=mounts,minions")
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let body = res.json();
    assert_eq!(body["character"]["name"], "Test Character");
    let empty = json!({ "total": 0, "items": [] });
    assert_eq!(body["mounts"], empty);
    assert_eq!(body["minions"], empty);

    // Character 2 does not exist.
    let res = request
        .get("/api/characters/2?include=mounts,minions")
        .await;
    assert_eq!(res.status, 404);
}
