# Agent guide for Ruststone

Ruststone is an Axum app compiled to WebAssembly for **Cloudflare Workers** (`worker` crate). It scrapes the FFXIV Lodestone and serves typed JSON. It has no database.

The Workers runtime sets some rules:
- Only `src/worker_entry.rs` may use the `worker` crate for I/O. Everything else builds and is tested natively.
- State in `ROUTER` is shared between requests. Never keep streams, responses or async locks there: Workers forbids using one request's I/O from another.
- `std::time::Instant` panics on wasm. Use `web_time`.
- Register routes inside `app::router`, so the bearer-token layer covers them.
- Files in `public/` are served to anyone, before the Worker and its token check. Put nothing private there, and no file whose path matches a route.

## Layout

```
src/worker_entry.rs        # wasm only: fetch handler, outbound HTTP (Fetcher impl)
src/app.rs                 # router: routes, MCP, bearer-token and CORS layers
src/auth.rs                # bearer-token check (fails closed)
src/cache.rs               # in-memory TTL cache, bounded by entries and bytes
src/error.rs               # JSON error body, logging
src/settings.rs            # typed settings from Worker vars
src/controllers/           # thin handlers: extract → lodestone.fetch → respond
src/mcp.rs                 # POST /mcp: tool table → in-process calls to the /api router
src/lodestone/
  mod.rs                   # Lodestone client, Fetcher and Page traits, PageKind, Cached<P>
  selector.rs              # Sel (compiled CSS + regex), ListSel, PagedSel
  selectors.rs             # Selectors: every vendored file, loaded at boot
  ids.rs                   # validated IDs / query values (400 on bad input)
  error.rs                 # LodestoneError → HTTP status
  pages/                   # one module per Lodestone page (output types + parsing)
public/                    # homepage at `/`: static, public, served without starting the Worker
assets/selectors/          # vendored lodestone-css-selectors (byte-for-byte)
assets/gear_tooltip.json   # our own gear selectors; replaces the outdated profile/gearset.json
tests/requests/            # request tests against a fixture Fetcher
tests/live/                # #[ignore] drift checks against the real Lodestone
```

## How a request flows

1. `auth::require_bearer` rejects requests without the token.
2. The handler extractors validate input: `Path<CharacterId>`, `Query<SearchQuery>`, and so on.
3. `Lodestone::fetch::<P>(req)` checks the cache. The key is `lodestone:{kind}:{region}:{json(req)}`.
4. On a miss, the `Fetcher` makes a GET and the upstream status is mapped to a `LodestoneError`.
5. The HTML is parsed with `P::parse`. Documents listed by `P::parts` (gear tooltips) are fetched and added, then the page is serialized once to a `RawValue`, and cached with `ttl(P::KIND)`.
6. The handler returns `Cached<P>` with `Cache-Control`. Cache hits never deserialize.

## Adding a Lodestone page

1. Vendor the selector file into `assets/selectors/` and update `UPSTREAM`.
2. In `src/lodestone/pages/<name>.rs`:
   - Write a `#[derive(Deserialize)] #[serde(rename_all = "SCREAMING_SNAKE_CASE")]` selector struct whose fields are `Sel`, `Option<Sel>`, `ListSel<E>`, `PagedSel<E>`, or nested groups.
   - Write a `#[derive(Serialize)]` output struct.
   - `impl Page`: `KIND`, `Request` (validated ID types), `url` (use `page_url`, which percent-encodes the path) and `parse`.
3. Add a field to `Selectors` and load it with `file!("…")`. A missing key or an invalid selector or regex fails the `vendored_selectors_load` test and every request.
4. If the page needs its own TTL, add a `PageKind` variant and map it in `CacheTtl::for_kind`.
5. Add a handler that calls `respond::<P>(…)`, add it to the `routes()` that `src/app.rs` merges, and add a request test plus a fixture in `tests/requests/fixtures.rs`.
6. Add a matching `Tool` entry to `TOOLS` in `src/mcp.rs` so MCP clients can reach it.

Conventions:
- Output enums use `#[serde(rename_all(serialize = "snake_case", deserialize = "UPPERCASE"))]`, so the same enum can key a selector file (`DARKKNIGHT`) and serialize idiomatically (`dark_knight`).
- Output types are `Serialize` only. The cache stores JSON and never reads it back into Rust types.
- Numeric Lodestone IDs are `NonZeroU64` newtypes. `0` is a 400. `timeout_ms` is non-zero. Display text stays `String`; closed language-independent sets are enums.

## Commands

```
npx wrangler dev
npx wrangler deploy
cargo test
cargo test -- --ignored   # live Lodestone
cargo clippy --all-features --all-targets -- -D warnings -W clippy::pedantic -W clippy::nursery -W rust-2018-idioms
```
