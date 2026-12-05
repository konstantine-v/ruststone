---
name: ruststone
description: Look up Final Fantasy XIV players and groups on the Lodestone through a Ruststone server, using its MCP tools or REST API. Use when asked about an FFXIV character (profile, gear, job levels, achievements, mounts, minions), a free company and its members, a linkshell, a cross-world linkshell, or a PvP team.
---

# Ruststone: FFXIV Lodestone lookups

Ruststone is a read-only API over the official FFXIV Lodestone. It is reachable two ways:

- **MCP tools** (preferred when connected): `search_characters`, `get_character`, `get_character_class_jobs`, `get_character_achievements`, `get_character_mounts`, `get_character_minions`, `search_free_companies`, `get_free_company`, `get_free_company_members`, `search_linkshells`, `get_linkshell`, `search_cwls`, `get_cwls`, `search_pvp_teams`, `get_pvp_team`.
- **REST**: `GET {base}/api/...`, where the default base is `http://localhost:5150`. Each tool maps to one route, e.g. `get_character` is `GET /api/characters/{id}?include=...`.

The full reference is in `docs/api.md` (responses, errors) and `docs/mcp.md` (tools, arguments) of the Ruststone repository.

## Workflow

1. **Find the ID.** Names aren't unique, so search first.
   - Characters, free companies and linkshells: `search_*` with `name`, plus `world` *or* `dc` when known. Never both, or it's a 400.
   - Cross-world linkshells and PvP teams: `search_cwls` / `search_pvp_teams` with `name` and optionally `dc`. These have no `world` argument.
   - Pick the result whose `name` and `world.name` match what the user said. If several match, ask the user or list them. Don't guess.
2. **Fetch details** with the matching `get_*` tool and the `id` from the search result.
3. **Bundle character sections.** `get_character` with `include: ["class_jobs", "achievements", "mounts", "minions"]` (any subset) fetches them in parallel in one call. Only fetch the sections you need.
4. **Page through lists.** Results have `pagination: { page, total_pages, next, prev }`. Call again with `page: next` until `next` is null. Only page as far as the question needs.

## Types that trip agents up

- **IDs are strings in tool calls.** Free company IDs are larger than 2^53 and get corrupted as JSON numbers. Character, free company and linkshell IDs are digit strings (`"12345678"`). CWLS and PvP team IDs are 40 hex characters.
- **Every field is present.** Missing data is `null`, never absent. The one exception is `include` sections you didn't request.
- **Private data.** A requested `include` section that is private is `null`. A private page fetched directly is an error with `private`. Report it as private, not as missing.
- **Enums are English snake_case** whatever the region: `job` (`dark_knight`, `white_mage`, …), `gender` (`male`/`female`), gear slots (`main_hand`, `ring1`, …), free company `focus`/`seeking` kinds, and grand companies (`maelstrom`, `adders`, `flames`). Display strings such as names, titles, ranks and races are in the server's Lodestone language.
- **Levels.** In `class_jobs.jobs[]`, `level: null` means the class isn't unlocked.
- **Times** are RFC 3339 UTC strings.

## Errors

A failed tool call has `isError: true` and text like `HTTP 404: {"error":"not_found",...}`. Over REST, it's the same status and body.

| `error` | Do this |
|---|---|
| `invalid_input` (400) | Fix the argument named in `description`. Don't retry unchanged |
| `not_found` (404) | Final. The ID doesn't exist. Re-check the search |
| `private` (403) | Final. Tell the user the player or group hides it |
| `rate_limited` (429), `maintenance` (503) | Tell the user. Retry only after waiting |
| `upstream_timeout` (504), `upstream_error` (502) | Retry once |
| `parse_error` (500) | The Lodestone layout changed. Report it, don't retry |

## Examples

Find a character's job levels:

1. `search_characters { "name": "Y'shtola Rhul", "world": "Gilgamesh" }` returns `items[0].id = 12345678`
2. `get_character { "id": "12345678", "include": ["class_jobs"] }` and read `class_jobs.jobs`

List everyone in a free company:

1. `search_free_companies { "name": "Seventh Heaven", "dc": "Aether" }` and pick the right `id` (a long digit string)
2. `get_free_company_members { "id": "9232238498621286345" }`, then repeat with `page: pagination.next` until null

Over REST:

```sh
curl -s 'http://localhost:5150/api/characters?name=Y%27shtola%20Rhul&world=Gilgamesh'
curl -s 'http://localhost:5150/api/characters/12345678?include=class_jobs,mounts'
```

Data is cached, for 30 minutes for profiles and 5 minutes for searches by default, so recent in-game changes may not show yet.
