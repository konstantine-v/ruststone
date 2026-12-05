//! [Model Context Protocol](https://modelcontextprotocol.io) endpoint.
//!
//! `POST /mcp` speaks the stateless streamable-HTTP transport (JSON-RPC in,
//! one JSON response out). Each tool is a thin description of one `/api`
//! route and is executed by calling the application router in-process, so
//! validation, caching and errors are exactly those of the REST API and the
//! two cannot drift apart.
//!
//! The JSON-RPC envelope, method parameters, results and tool schemas are
//! all typed; only tool arguments (checked against [`Param`]) and API
//! response bodies are handled as raw JSON.

use std::collections::BTreeMap;

use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{header, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router as AxumRouter,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tower::ServiceExt;
use url::form_urlencoded;

const LATEST_PROTOCOL: &str = "2025-06-18";
const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// Upper bound on a tool result read back from the router.
const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;

const INSTRUCTIONS: &str = "Read-only access to the FFXIV Lodestone: characters, free companies, \
linkshells, cross-world linkshells (CWLS) and PvP teams. Search by name first to find an ID, then \
call the matching get_* tool. Pass IDs as strings: free company IDs do not fit in a JSON double. \
Narrow searches with `world` or `dc`, never both. Lists are paged: follow `pagination.next` with \
`page`. On get_character, `include` fetches extra sections in one call; a section the player keeps \
private is `null`. Errors come back as tool errors with the HTTP status and an `error` code: \
`invalid_input` (fix the arguments), `not_found`, `private`, `rate_limited` and `maintenance` \
(retry later), `upstream_timeout`/`upstream_error` (retry once).";

// ----- tool table -------------------------------------------------------------

/// What a tool argument is. Each kind has a JSON schema that mirrors the
/// API's own validation (`crate::lodestone::ids`), and a matching check in
/// [`Param::encode`].
#[derive(Clone, Copy)]
enum Kind {
    /// Non-zero numeric Lodestone ID, sent as a string (free company IDs
    /// exceed 2^53). A JSON integer is accepted too.
    NumericId,
    /// 40-hex-character ID (CWLS, PvP teams).
    HashId,
    /// Free-text search term.
    Name,
    /// World or data center name.
    Place,
    Page,
    /// Comma-joined `include=` sections.
    Include(&'static [&'static str]),
}

const NUMERIC_ID_PATTERN: &str = "^[1-9][0-9]{0,19}$";
const HASH_ID_PATTERN: &str = "^[0-9A-Fa-f]{40}$";
const PLACE_PATTERN: &str = "^[A-Za-z]{2,20}$";

struct Param {
    name: &'static str,
    kind: Kind,
    required: bool,
    description: &'static str,
}

impl Param {
    /// IDs are substituted into `{name}` in the path; everything else goes
    /// into the query string.
    const fn in_path(&self) -> bool {
        matches!(self.kind, Kind::NumericId | Kind::HashId)
    }
}

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    path: &'static str,
    params: &'static [Param],
}

const fn param(name: &'static str, kind: Kind, required: bool, description: &'static str) -> Param {
    Param {
        name,
        kind,
        required,
        description,
    }
}

const fn numeric_id(description: &'static str) -> Param {
    param("id", Kind::NumericId, true, description)
}

const fn hash_id(description: &'static str) -> Param {
    param("id", Kind::HashId, true, description)
}

const fn page(description: &'static str) -> Param {
    param("page", Kind::Page, false, description)
}

const fn include(sections: &'static [&'static str], description: &'static str) -> Param {
    param("include", Kind::Include(sections), false, description)
}

const NAME: Param = param(
    "name",
    Kind::Name,
    true,
    "Name to search for (1-64 characters).",
);
const WORLD: Param = param(
    "world",
    Kind::Place,
    false,
    "Restrict to one world, e.g. `Gilgamesh`. Do not combine with `dc`.",
);
const DC: Param = param(
    "dc",
    Kind::Place,
    false,
    "Restrict to one data center, e.g. `Aether`. Do not combine with `world`.",
);
const DC_ONLY: Param = param(
    "dc",
    Kind::Place,
    false,
    "Restrict to one data center, e.g. `Aether`. (These are cross-world; there is no `world` filter.)",
);
const SEARCH_PAGE: Param = page("1-based result page (default 1).");
const MEMBER_PAGE: Param = page("1-based page of the member list (default 1).");

const TOOLS: &[Tool] = &[
    Tool {
        name: "search_characters",
        title: "Search characters",
        description: "Search FFXIV characters by name. Returns matches with their Lodestone IDs.",
        path: "/api/characters",
        params: &[NAME, WORLD, DC, SEARCH_PAGE],
    },
    Tool {
        name: "get_character",
        title: "Character profile",
        description: "Get a character's profile by Lodestone ID. Use `include` to fetch class/job \
                      levels, achievements (first page), mounts and minions in the same call.",
        path: "/api/characters/{id}",
        params: &[
            numeric_id("Lodestone character ID."),
            include(
                &["class_jobs", "achievements", "mounts", "minions"],
                "Extra sections to fetch. A section the player keeps private comes back `null`.",
            ),
        ],
    },
    Tool {
        name: "get_character_class_jobs",
        title: "Character class/job levels",
        description: "Get a character's class and job levels, including Bozja and Eureka.",
        path: "/api/characters/{id}/class_jobs",
        params: &[numeric_id("Lodestone character ID.")],
    },
    Tool {
        name: "get_character_achievements",
        title: "Character achievements",
        description: "Get a page of a character's achievements, with total points and pagination.",
        path: "/api/characters/{id}/achievements",
        params: &[
            numeric_id("Lodestone character ID."),
            page("1-based achievements page (default 1)."),
        ],
    },
    Tool {
        name: "get_character_mounts",
        title: "Character mounts",
        description: "Get the mounts a character owns.",
        path: "/api/characters/{id}/mounts",
        params: &[numeric_id("Lodestone character ID.")],
    },
    Tool {
        name: "get_character_minions",
        title: "Character minions",
        description: "Get the minions a character owns.",
        path: "/api/characters/{id}/minions",
        params: &[numeric_id("Lodestone character ID.")],
    },
    Tool {
        name: "search_free_companies",
        title: "Search free companies",
        description: "Search free companies by name. Returns matches with their Lodestone IDs.",
        path: "/api/free_companies",
        params: &[NAME, WORLD, DC, SEARCH_PAGE],
    },
    Tool {
        name: "get_free_company",
        title: "Free company profile",
        description: "Get a free company by Lodestone ID. `include=members` adds the first page \
                      of members.",
        path: "/api/free_companies/{id}",
        params: &[
            numeric_id("Lodestone free company ID (a large integer, pass it as a string)."),
            include(&["members"], "Extra sections to fetch."),
        ],
    },
    Tool {
        name: "get_free_company_members",
        title: "Free company members",
        description: "Get a page of a free company's members.",
        path: "/api/free_companies/{id}/members",
        params: &[numeric_id("Lodestone free company ID."), MEMBER_PAGE],
    },
    Tool {
        name: "search_linkshells",
        title: "Search linkshells",
        description: "Search (world) linkshells by name. Returns matches with their IDs.",
        path: "/api/linkshells",
        params: &[NAME, WORLD, DC, SEARCH_PAGE],
    },
    Tool {
        name: "get_linkshell",
        title: "Linkshell",
        description: "Get a linkshell and a page of its members.",
        path: "/api/linkshells/{id}",
        params: &[numeric_id("Lodestone linkshell ID."), MEMBER_PAGE],
    },
    Tool {
        name: "search_cwls",
        title: "Search cross-world linkshells",
        description: "Search cross-world linkshells by name. Returns matches with their IDs.",
        path: "/api/cwls",
        params: &[NAME, DC_ONLY, SEARCH_PAGE],
    },
    Tool {
        name: "get_cwls",
        title: "Cross-world linkshell",
        description: "Get a cross-world linkshell and a page of its members.",
        path: "/api/cwls/{id}",
        params: &[
            hash_id("Cross-world linkshell ID (40 hexadecimal characters)."),
            MEMBER_PAGE,
        ],
    },
    Tool {
        name: "search_pvp_teams",
        title: "Search PvP teams",
        description: "Search PvP teams by name. Returns matches with their IDs.",
        path: "/api/pvp_teams",
        params: &[NAME, DC_ONLY, SEARCH_PAGE],
    },
    Tool {
        name: "get_pvp_team",
        title: "PvP team",
        description: "Get a PvP team and its members.",
        path: "/api/pvp_teams/{id}",
        params: &[hash_id("PvP team ID (40 hexadecimal characters).")],
    },
];

// ----- schemas ----------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolDescription {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    input_schema: InputSchema,
    annotations: ToolAnnotations,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InputSchema {
    #[serde(rename = "type")]
    ty: &'static str,
    properties: BTreeMap<&'static str, ParamSchema>,
    required: Vec<&'static str>,
    additional_properties: bool,
}

/// The subset of JSON Schema the tool arguments need.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ParamSchema {
    #[serde(rename = "type")]
    ty: &'static str,
    description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_length: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_length: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    minimum: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maximum: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    items: Option<EnumSchema>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unique_items: Option<bool>,
}

#[derive(Serialize)]
struct EnumSchema {
    #[serde(rename = "type")]
    ty: &'static str,
    #[serde(rename = "enum")]
    values: &'static [&'static str],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
struct ToolAnnotations {
    title: &'static str,
    read_only_hint: bool,
    destructive_hint: bool,
    idempotent_hint: bool,
    open_world_hint: bool,
}

impl Param {
    const fn schema(&self) -> ParamSchema {
        let mut schema = ParamSchema {
            ty: "string",
            description: self.description,
            pattern: None,
            min_length: None,
            max_length: None,
            minimum: None,
            maximum: None,
            items: None,
            unique_items: None,
        };
        match self.kind {
            Kind::NumericId => schema.pattern = Some(NUMERIC_ID_PATTERN),
            Kind::HashId => schema.pattern = Some(HASH_ID_PATTERN),
            Kind::Place => schema.pattern = Some(PLACE_PATTERN),
            Kind::Name => {
                schema.min_length = Some(1);
                schema.max_length = Some(64);
            }
            Kind::Page => {
                schema.ty = "integer";
                schema.minimum = Some(1);
                schema.maximum = Some(u16::MAX);
            }
            Kind::Include(sections) => {
                schema.ty = "array";
                schema.items = Some(EnumSchema {
                    ty: "string",
                    values: sections,
                });
                schema.unique_items = Some(true);
            }
        }
        schema
    }

    /// Checks one argument against its kind and renders it for the URI.
    /// The API validates again; this only gives a clearer message first and
    /// keeps path separators out of the URI.
    fn encode(&self, value: &Value) -> Result<String, String> {
        let bad = |want: &str| format!("`{}` must be {want}", self.name);
        match (self.kind, value) {
            (Kind::NumericId, Value::String(s))
                if !s.starts_with('0')
                    && (1..=20).contains(&s.len())
                    && s.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Ok(s.clone())
            }
            (Kind::NumericId, Value::Number(n)) if n.as_u64().is_some_and(|v| v != 0) => {
                Ok(n.to_string())
            }
            (Kind::NumericId, _) => Err(bad("a non-zero numeric ID, as a string")),
            (Kind::HashId, Value::String(s))
                if s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                Ok(s.clone())
            }
            (Kind::HashId, _) => Err(bad("40 hexadecimal characters")),
            (Kind::Name, Value::String(s)) => Ok(s.clone()),
            (Kind::Name, _) => Err(bad("a string")),
            (Kind::Place, Value::String(s))
                if (2..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphabetic()) =>
            {
                Ok(s.clone())
            }
            (Kind::Place, _) => Err(bad("2 to 20 ASCII letters")),
            (Kind::Page, Value::Number(n))
                if n.as_u64()
                    .is_some_and(|v| (1..=u64::from(u16::MAX)).contains(&v)) =>
            {
                Ok(n.to_string())
            }
            (Kind::Page, _) => Err(bad("an integer from 1 to 65535")),
            (Kind::Include(allowed), Value::Array(items)) => {
                let mut names = Vec::with_capacity(items.len());
                for item in items {
                    match item.as_str() {
                        Some(s) if allowed.contains(&s) => names.push(s),
                        _ => return Err(bad(&format!("a list of: {}", allowed.join(", ")))),
                    }
                }
                Ok(names.join(","))
            }
            (Kind::Include(allowed), _) => Err(bad(&format!("a list of: {}", allowed.join(", ")))),
        }
    }
}

impl Tool {
    fn describe(&self) -> ToolDescription {
        ToolDescription {
            name: self.name,
            title: self.title,
            description: self.description,
            input_schema: InputSchema {
                ty: "object",
                properties: self.params.iter().map(|p| (p.name, p.schema())).collect(),
                required: self
                    .params
                    .iter()
                    .filter(|p| p.required)
                    .map(|p| p.name)
                    .collect(),
                additional_properties: false,
            },
            annotations: ToolAnnotations {
                title: self.title,
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: true,
            },
        }
    }

    /// Turns tool arguments into a request URI, or says what is wrong with them.
    fn uri(&self, args: &Map<String, Value>) -> Result<String, String> {
        if let Some(unknown) = args
            .keys()
            .find(|k| !self.params.iter().any(|p| p.name == k.as_str()))
        {
            return Err(format!("unknown argument `{unknown}`"));
        }

        let mut path = self.path.to_owned();
        let mut query = form_urlencoded::Serializer::new(String::new());
        for p in self.params {
            let Some(value) = args.get(p.name).filter(|v| !v.is_null()) else {
                if p.required {
                    return Err(format!("missing required argument `{}`", p.name));
                }
                continue;
            };
            let value = p.encode(value)?;
            if p.in_path() {
                path = path.replace(&format!("{{{}}}", p.name), &value);
            } else {
                query.append_pair(p.name, &value);
            }
        }
        let query = query.finish();
        Ok(if query.is_empty() {
            path
        } else {
            format!("{path}?{query}")
        })
    }
}

// ----- JSON-RPC ---------------------------------------------------------------

/// The only JSON-RPC version there is; anything else is an invalid request.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
enum JsonRpc {
    #[default]
    #[serde(rename = "2.0")]
    V2,
}

/// A request ID. JSON-RPC allows strings and numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum RpcId {
    Number(i64),
    String(String),
}

#[derive(Debug, Deserialize)]
struct RpcRequest {
    #[serde(rename = "jsonrpc")]
    _jsonrpc: JsonRpc,
    /// Absent for notifications, which get no reply.
    #[serde(default)]
    id: Option<RpcId>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitializeParams {
    protocol_version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Map<String, Value>,
}

#[derive(Serialize)]
struct RpcResponse {
    jsonrpc: JsonRpc,
    /// `null` only when the request was unreadable.
    id: Option<RpcId>,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Result(RpcResult),
    Error(RpcError),
}

#[derive(Serialize)]
#[serde(untagged)]
enum RpcResult {
    Initialize(InitializeResult),
    Tools(ToolList),
    Call(CallToolResult),
    Empty(Empty),
}

#[derive(Serialize)]
struct Empty {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InitializeResult {
    protocol_version: &'static str,
    capabilities: Capabilities,
    server_info: ServerInfo,
    instructions: &'static str,
}

#[derive(Serialize)]
struct Capabilities {
    tools: ToolsCapability,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolsCapability {
    list_changed: bool,
}

#[derive(Serialize)]
struct ServerInfo {
    name: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct ToolList {
    tools: Vec<ToolDescription>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CallToolResult {
    content: [TextContent; 1],
    /// The API's JSON object, for clients that read structured output.
    #[serde(skip_serializing_if = "Option::is_none")]
    structured_content: Option<Map<String, Value>>,
    is_error: bool,
}

#[derive(Serialize)]
struct TextContent {
    #[serde(rename = "type")]
    ty: &'static str,
    text: String,
}

impl CallToolResult {
    const fn error(text: String) -> Self {
        Self {
            content: [TextContent { ty: "text", text }],
            structured_content: None,
            is_error: true,
        }
    }

    fn success(text: String) -> Self {
        Self {
            structured_content: serde_json::from_str(&text).ok(),
            content: [TextContent { ty: "text", text }],
            is_error: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum ErrorCode {
    Parse,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
}

impl ErrorCode {
    const fn code(self) -> i32 {
        match self {
            Self::Parse => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
        }
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.code())
    }
}

#[derive(Serialize)]
struct RpcError {
    code: ErrorCode,
    message: String,
}

impl RpcResponse {
    const fn result(id: Option<RpcId>, result: RpcResult) -> Self {
        Self {
            jsonrpc: JsonRpc::V2,
            id,
            outcome: Outcome::Result(result),
        }
    }

    fn error(id: Option<RpcId>, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: JsonRpc::V2,
            id,
            outcome: Outcome::Error(RpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// Deserializes method params; a missing `params` is the same as `{}`.
fn params<T: for<'de> Deserialize<'de>>(params: Option<Value>) -> Result<T, String> {
    serde_json::from_value(params.unwrap_or_else(|| Value::Object(Map::new())))
        .map_err(|e| format!("invalid params: {e}"))
}

/// Runs one tool through the application router.
async fn call_tool(api: AxumRouter, call: CallParams) -> Result<CallToolResult, String> {
    let tool = TOOLS
        .iter()
        .find(|t| t.name == call.name)
        .ok_or_else(|| format!("unknown tool `{}`", call.name))?;
    let uri = match tool.uri(&call.arguments) {
        Ok(uri) => uri,
        Err(message) => return Ok(CallToolResult::error(message)),
    };

    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let Ok(response) = api.oneshot(request).await;
    let status = response.status();
    let body = to_bytes(response.into_body(), MAX_RESULT_BYTES)
        .await
        .map_err(|e| format!("could not read response: {e}"))?;
    let body = String::from_utf8_lossy(&body).into_owned();

    Ok(if status.is_success() {
        CallToolResult::success(body)
    } else {
        CallToolResult::error(format!("HTTP {}: {body}", status.as_u16()))
    })
}

/// Handles one JSON-RPC message; `None` for notifications (no reply).
async fn dispatch(api: AxumRouter, req: RpcRequest) -> Option<RpcResponse> {
    let id = Some(req.id?);
    let invalid = |id, message| RpcResponse::error(id, ErrorCode::InvalidParams, message);
    Some(match req.method.as_str() {
        "initialize" => match params::<InitializeParams>(req.params) {
            Ok(p) => {
                let protocol_version = p
                    .protocol_version
                    .and_then(|v| SUPPORTED_PROTOCOLS.into_iter().find(|s| *s == v))
                    .unwrap_or(LATEST_PROTOCOL);
                RpcResponse::result(
                    id,
                    RpcResult::Initialize(InitializeResult {
                        protocol_version,
                        capabilities: Capabilities {
                            tools: ToolsCapability {
                                list_changed: false,
                            },
                        },
                        server_info: ServerInfo {
                            name: env!("CARGO_PKG_NAME"),
                            version: env!("CARGO_PKG_VERSION"),
                        },
                        instructions: INSTRUCTIONS,
                    }),
                )
            }
            Err(message) => invalid(id, message),
        },
        "ping" => RpcResponse::result(id, RpcResult::Empty(Empty {})),
        "tools/list" => RpcResponse::result(
            id,
            RpcResult::Tools(ToolList {
                tools: TOOLS.iter().map(Tool::describe).collect(),
            }),
        ),
        "tools/call" => match params::<CallParams>(req.params) {
            Ok(call) => match call_tool(api, call).await {
                Ok(result) => RpcResponse::result(id, RpcResult::Call(result)),
                Err(message) => invalid(id, message),
            },
            Err(message) => invalid(id, message),
        },
        other => RpcResponse::error(
            id,
            ErrorCode::MethodNotFound,
            format!("method not found: {other}"),
        ),
    })
}

async fn handle(State(api): State<AxumRouter>, body: axum::body::Bytes) -> Response {
    let value: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(e) => {
            return Json(RpcResponse::error(
                None,
                ErrorCode::Parse,
                format!("parse error: {e}"),
            ))
            .into_response()
        }
    };
    // Echo the ID back even when the rest of the envelope is wrong.
    let id = value.get("id").and_then(|id| RpcId::deserialize(id).ok());
    let req = match RpcRequest::deserialize(value) {
        Ok(req) => req,
        Err(e) => {
            return Json(RpcResponse::error(
                id,
                ErrorCode::InvalidRequest,
                format!("invalid request: {e}"),
            ))
            .into_response()
        }
    };
    // Notifications are acknowledged with no body.
    dispatch(api, req).await.map_or_else(
        || StatusCode::ACCEPTED.into_response(),
        |reply| Json(reply).into_response(),
    )
}

/// Mounts `POST /mcp`. Call after every other route is registered: the tools
/// run against a snapshot of `router`.
pub fn mount(router: AxumRouter) -> AxumRouter {
    let mcp = AxumRouter::new()
        .route("/mcp", post(handle))
        .with_state(router.clone());
    router.merge(mcp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn params_match_the_api_bounds() {
        let page = page("p");
        assert!(page.encode(&json!(0)).is_err());
        assert!(page.encode(&json!(u32::from(u16::MAX) + 1)).is_err());
        assert_eq!(page.encode(&json!(2)).unwrap(), "2");

        let id = numeric_id("i");
        assert!(id.encode(&json!(0)).is_err());
        assert!(id.encode(&json!("0")).is_err());
        assert!(id.encode(&json!("12a")).is_err());
        assert_eq!(id.encode(&json!(12)).unwrap(), "12");
        assert_eq!(
            id.encode(&json!("9229142273877347144")).unwrap(),
            "9229142273877347144"
        );
        assert!(id.encode(&json!("../x")).is_err());

        let hash = hash_id("h");
        assert!(hash.encode(&json!("abc")).is_err());
        assert!(hash.encode(&json!("a".repeat(40))).is_ok());

        assert!(WORLD.encode(&json!("Gil&x=1")).is_err());
        assert!(WORLD.encode(&json!("Gilgamesh")).is_ok());
    }

    #[test]
    fn every_tool_is_described_with_its_path_params() {
        for tool in TOOLS {
            let description = serde_json::to_value(tool.describe()).unwrap();
            assert_eq!(description["inputSchema"]["additionalProperties"], false);
            for p in tool.params.iter().filter(|p| p.in_path()) {
                assert!(
                    tool.path.contains(&format!("{{{}}}", p.name)),
                    "{}: `{}` is not in {}",
                    tool.name,
                    p.name,
                    tool.path
                );
            }
        }
    }

    #[test]
    fn responses_are_well_formed_json_rpc() {
        let ok = serde_json::to_value(RpcResponse::result(
            Some(RpcId::Number(7)),
            RpcResult::Empty(Empty {}),
        ))
        .unwrap();
        assert_eq!(ok, json!({ "jsonrpc": "2.0", "id": 7, "result": {} }));

        let err = serde_json::to_value(RpcResponse::error(None, ErrorCode::Parse, "x")).unwrap();
        assert_eq!(
            err,
            json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "x" } })
        );
    }
}
