# Ruststone documentation

Ruststone is a read-only JSON API for the [FFXIV Lodestone](https://na.finalfantasyxiv.com/lodestone/). It fetches Lodestone pages, parses them with the vendored [lodestone-css-selectors](https://github.com/xivapi/lodestone-css-selectors), and returns typed JSON. The same data is available to AI agents as an [MCP](https://modelcontextprotocol.io) server.

| Document | What's in it |
|---|---|
| [api.md](api.md) | Every REST route, its parameters, response shapes and errors |
| [mcp.md](mcp.md) | Connecting an agent to `POST /mcp`, the tools, and how to use them |
| This page | Running, configuration, caching, and conventions shared by both |

## What you can look up

| Thing | Search by name | Get by ID | Extra pages |
|---|---|---|---|
| Character | yes (world or DC) | profile, attributes and gear | class/job levels, achievements, mounts, minions |
| Free company | yes (world or DC) | profile, focus, seeking, reputation, estate | members |
| Linkshell | yes (world or DC) | name + members | — |
| Cross-world linkshell (CWLS) | yes (DC only) | name, DC + members | — |
| PvP team | yes (DC only) | name, DC, crest + members | — |

Everything is `GET`. Nothing writes to the Lodestone.

## Running

```sh
cargo loco start                      # http://localhost:5150
LOCO_ENV=production cargo loco start  # JSON logs, binds 0.0.0.0
docker build -t ruststone . && docker run -p 5150:5150 ruststone
```

Health checks: `GET /_ping` and `GET /_readiness`.

## Configuration

Environment variables:

| Variable | Default | Meaning |
|---|---|---|
| `LODESTONE_REGION` | `na` | `na`, `eu`, `fr`, `de` or `jp`. Sets the host and the language of scraped text |
| `PORT` | `5150` | Listen port |
| `BINDING` | `localhost` (dev), `0.0.0.0` (prod) | Listen address |
| `LOG_LEVEL` | `debug` (dev), `info` (prod) | `trace` … `error` |
| `HOST`¹ | `http://localhost` | Public base URL |
| `CACHE_MAX_ENTRIES`¹ | `50000` | In-memory cache size, in entries |
| `LODESTONE_TIMEOUT_MS`¹ | `10000` | Upstream request timeout. Must be > 0 |
| `LODESTONE_MAX_CONCURRENT`¹ | `16` | Max simultaneous upstream requests. Must be > 0 |

¹ Read by `config/production.yaml` only. In development, edit `config/development.yaml`.

Everything else is under `settings:` in `config/{development,production,test}.yaml` (typed in `src/settings.rs`). Unknown keys and invalid values stop the server at boot.

```yaml
settings:
  lodestone:
    region: na
    base_url: https://proxy.example/lodestone/   # optional override
    timeout_ms: 10000
    max_concurrent: 16
  cache_ttl_secs:          # 0 disables caching for that kind
    character: 1800
    class_jobs: 1800
    achievements: 3600
    mounts: 3600
    minions: 3600
    free_company: 3600
    members: 3600          # free company members
    linkshell: 3600        # linkshells and CWLS
    pvp_team: 3600
    search: 300
```

## Caching

- Each parsed page is cached as JSON for its kind's TTL. Cache keys include the region.
- A cache hit is served as stored. Ruststone does not re-check the Lodestone until the TTL expires.
- Responses carry `Cache-Control: public, max-age=<ttl>`. A response with `include=` sections uses the shortest TTL among its parts.
- Errors are never cached.

## Conventions

These apply to both REST and MCP.

- **Every field is present.** A value the Lodestone didn't show is `null`, not missing. A list with nothing in it is `[]`. The one exception is `include=` sections you didn't ask for: those keys are left out.
- **IDs.** Character, free company and linkshell IDs are positive integers. CWLS and PvP team IDs are 40 hexadecimal characters (returned lowercase). Free company IDs exceed 2^53, so read them with a bigint-safe JSON parser, or pass them around as strings.
- **Localized text stays text.** Names, titles, ranks, races, recruitment labels and similar fields are in the region's language. Closed sets are lowercase `snake_case` enums whatever the region: jobs, gender, gear slots, free company focus/seeking, grand companies.
- **Timestamps** are RFC 3339 UTC strings, e.g. `"2019-06-25T14:03:12Z"`.
- **Images** are absolute URLs.
- **Strict input.** Bad input gets a `400` before any Lodestone request is made: a malformed ID, a page of `0`, both `world` and `dc`, or an unknown query parameter.

## Security

Ruststone has no auth. `POST /mcp` in particular should sit behind your own proxy if the server is reachable from outside. CORS allows `GET` from any origin.
