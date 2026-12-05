# Ruststone

A fast, typed [Lodestone](https://na.finalfantasyxiv.com/lodestone/) parser and JSON API for Final Fantasy XIV, built with [Loco](https://loco.rs). It is a Rust rebuild of [xivapi/nodestone](https://github.com/xivapi/nodestone) and is driven by the same [lodestone-css-selectors](https://github.com/xivapi/lodestone-css-selectors) files.

- **Typed end to end.** IDs, query values and responses are Rust types. Bad input gets a `400` before any upstream request is made.
- **Fast.** It uses one pooled HTTP client, parses HTML off the async runtime, caps concurrent upstream requests, and caches serialized JSON, so a cache hit skips parsing entirely.
- **Small.** There is no database, auth, mailer or job queue.

## Running

```sh
cargo loco start                      # http://localhost:5150
LOCO_ENV=production cargo loco start  # JSON logs, binds 0.0.0.0
```

Set `LODESTONE_REGION` to `na`, `eu`, `fr`, `de` or `jp` to change the regional site. Also available: `PORT`, `LOG_LEVEL`, `CACHE_MAX_ENTRIES`, `LODESTONE_TIMEOUT_MS` and `LODESTONE_MAX_CONCURRENT`. Everything else lives under `settings:` in `config/*.yaml` (see `src/settings.rs`). Unknown keys fail at boot.

## Documentation

- **[docs/README.md](docs/README.md)**: what you can look up, configuration, caching, and conventions
- **[docs/api.md](docs/api.md)**: every REST route, parameter, response shape and error
- **[docs/mcp.md](docs/mcp.md)**: the MCP server (`POST /mcp`) and its tools

```sh
curl -s 'http://localhost:5150/api/characters?name=Y%27shtola&world=Gilgamesh'
curl -s 'http://localhost:5150/api/characters/12345678?include=class_jobs,mounts'
claude mcp add --transport http ruststone http://localhost:5150/mcp
```

## For agents

- Using the API or MCP from an agent: [`skills/ruststone/SKILL.md`](skills/ruststone/SKILL.md) is a ready-made [Agent Skill](https://agentskills.io). Copy it into your agent's skills directory, e.g. `~/.claude/skills/ruststone/`.
- Working on this codebase: [AGENTS.md](AGENTS.md) (also loaded through `CLAUDE.md`). [`.mcp.json`](.mcp.json) registers the local MCP server for agents started in this repo.

## Development

```sh
cargo test                       # unit tests + request tests against a local fixture server
cargo test -- --ignored          # live checks against the real Lodestone (selector drift)
cargo loco routes
```

The selector files are vendored in `assets/selectors/`; `UPSTREAM` records the source commit. See [AGENTS.md](AGENTS.md) for how the code fits together and how to add a page.
