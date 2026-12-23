# Ruststone

A fast, typed [Lodestone](https://na.finalfantasyxiv.com/lodestone/) parser and JSON API for Final Fantasy XIV, running on [Cloudflare Workers](https://developers.cloudflare.com/workers/) with [workers-rs](https://github.com/cloudflare/workers-rs) and Axum. It is a Rust rebuild of [xivapi/nodestone](https://github.com/xivapi/nodestone) and is driven by the same [lodestone-css-selectors](https://github.com/xivapi/lodestone-css-selectors) files.

- **Typed end to end.** IDs, query values and responses are Rust types. Bad input gets a `400` before any upstream request is made.
- **Fast.** It compiles to WebAssembly and caches serialized JSON in memory, so a cache hit skips parsing entirely.
- **Small.** There is no database or job queue.

## Running

You need Rust with the `wasm32-unknown-unknown` target, and Node for `npx wrangler`.

```sh
echo "API_TOKEN=$(openssl rand -hex 32)" > .dev.vars   # local token, gitignored
npx wrangler dev                                       # http://localhost:8787
npx wrangler deploy
```

Set these under `vars` in `wrangler.jsonc`. Invalid values make every request fail.

| Variable | Default | Meaning |
|---|---|---|
| `LODESTONE_REGION` | `na` | `na`, `eu`, `fr`, `de` or `jp` |
| `LODESTONE_BASE_URL` | | overrides the regional site |
| `LODESTONE_TIMEOUT_MS` | `10000` | upstream timeout |
| `CACHE_MAX_ENTRIES` | `2000` | cached pages per isolate |
| `CACHE_TTL_SECS` | | JSON object of per-page TTLs, e.g. `{"search":60}` (see `src/settings.rs`) |

## Authentication

The homepage at `/` is public. Every other route, including `/mcp` and `/_health`, needs `Authorization: Bearer <API_TOKEN>`. Anything else is `401` and never reaches the Lodestone. If the `API_TOKEN` secret is missing or shorter than 32 characters, every request but the homepage is `503`.

Replacing the secret revokes the old token:

```sh
npx wrangler secret put API_TOKEN
```

## API

All routes are `GET`. Responses are JSON with `Cache-Control: private, max-age=<cache TTL>`.

| Route | Query | Returns |
|---|---|---|
| `/api/characters` | `name`, `world` \| `dc`, `page` | character search |
| `/api/characters/{id}` | `include=class_jobs,achievements,mounts,minions` | `{ character, …included }` |
| `/api/characters/{id}/class_jobs` | | class/job levels, Bozja, Eureka |
| `/api/characters/{id}/achievements` | `page` | achievements, points, pagination |
| `/api/characters/{id}/mounts` | | mounts |
| `/api/characters/{id}/minions` | | minions |
| `/api/free_companies` | `name`, `world` \| `dc`, `page` | free company search |
| `/api/free_companies/{id}` | `include=members` | `{ free_company, members? }` |
| `/api/free_companies/{id}/members` | `page` | members |
| `/api/linkshells` · `/api/linkshells/{id}` | search / `page` | linkshell and its members |
| `/api/cwls` · `/api/cwls/{id}` | `name`, `dc` / `page` | cross-world linkshell and its members |
| `/api/pvp_teams` · `/api/pvp_teams/{id}` | `name`, `dc` | PvP team and its members |

Sections added with `include=` are fetched concurrently with the main page. A section you didn't request is left out of the response. A section the Lodestone reports as private is `null`. `mounts` and `minions` are empty for a character that has none; their own routes return `404`, because the Lodestone does not say whether the character exists.

The API uses these status codes:

| Status | Meaning |
|---|---|
| 400 | invalid input |
| 401 | missing or wrong bearer token |
| 404 | not on the Lodestone |
| 403 | private |
| 429 | the Lodestone is rate limiting |
| 503 | Lodestone maintenance, or `API_TOKEN` is not set |
| 504 | the Lodestone timed out |
| 502 | other upstream failure |

Error bodies look like `{"error": "not_found", "description": "…"}`.

## Examples

```sh
curl -s -H "Authorization: Bearer $API_TOKEN" 'http://localhost:8787/api/characters?name=Y%27shtola&world=Gilgamesh'
curl -s -H "Authorization: Bearer $API_TOKEN" 'http://localhost:8787/api/characters/12345678?include=class_jobs,mounts'
curl -s -H "Authorization: Bearer $API_TOKEN" 'http://localhost:8787/api/free_companies/9232238498621286345?include=members'
```

A zero ID, a page of `0`, or a world name with characters other than ASCII letters is `400` and does not call the Lodestone. `include` sections that were not requested are omitted. A requested section the Lodestone marks private is `null`. Other upstream failures fail the whole response.

Free company IDs do not fit in a JavaScript number. Pass them as strings to MCP, and parse REST JSON with a bigint-capable decoder if you need the exact ID.

## Pitfalls

- The Lodestone serves gear one item at a time, so an uncached character costs up to 14 upstream requests, not one. Rate-limited gear requests are retried for about 2.5 seconds before the response becomes `429`.
- The regional site localizes scraped text (names of ranks, recruitment, focus labels). Those fields stay strings. Jobs, gender, and free company focus are enums because the selector files name them in English.
- `LODESTONE_REGION` changes both the host and the language of those strings. Cache keys include the region.
- The cache lives in the Worker isolate. Each isolate has its own, and Cloudflare can drop it at any time.
- A cache hit returns the stored JSON and does not re-check the Lodestone until the TTL for that page kind expires. `cache_ttl_secs` of `0` skips the cache for that kind.
- Selector drift against the live site is `cargo test -- --ignored`, not the default test run.

## MCP

`POST /mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server (stateless streamable HTTP) that exposes the API as read-only tools: `search_characters`, `get_character`, `get_character_class_jobs`, `get_character_achievements`, `get_character_mounts`, `get_character_minions`, `search_free_companies`, `get_free_company`, `get_free_company_members`, `search_linkshells`, `get_linkshell`, `search_cwls`, `get_cwls`, `search_pvp_teams` and `get_pvp_team`. IDs are passed as strings.

Tools call the `/api` router in-process, so validation, caching and error handling match the REST API. Add a route and a tool entry in `src/mcp.rs` together.

```sh
claude mcp add --transport http ruststone https://<your-worker>/mcp --header "Authorization: Bearer $API_TOKEN"
```

## Development

```sh
cargo test                       # unit tests + request tests against fixtures
cargo test -- --ignored          # live checks against the real Lodestone (selector drift)
```

The selector files are vendored in `assets/selectors/`; `UPSTREAM` records the source commit. See [AGENTS.md](AGENTS.md) for how the code fits together and how to add a page.
