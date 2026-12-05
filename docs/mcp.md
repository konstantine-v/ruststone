# MCP server

`POST /mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server. It uses the stateless streamable-HTTP transport: one JSON-RPC message in, one JSON response out, with no sessions or SSE. Supported protocol versions are `2025-06-18` (the default), `2025-03-26` and `2024-11-05`.

Each tool maps to one REST route and runs it in-process, so validation, caching, errors and response bodies are exactly those in [api.md](api.md).

## Connect

**Claude Code**

```sh
claude mcp add --transport http ruststone http://localhost:5150/mcp
```

Claude Code sessions started inside this repository pick the server up from [`.mcp.json`](../.mcp.json).

**Any client with a JSON config** (Claude Desktop via a bridge, Cursor, VS Code, …):

```json
{
  "mcpServers": {
    "ruststone": { "type": "http", "url": "http://localhost:5150/mcp" }
  }
}
```

**By hand**

```sh
curl -s localhost:5150/mcp -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search_characters","arguments":{"name":"Y'"'"'shtola Rhul","world":"Gilgamesh"}}}'
```

The endpoint has no auth. Put a proxy in front of it before exposing it.

## Tools

All tools are read-only, idempotent and talk to the Lodestone (`readOnlyHint`, `idempotentHint`, `openWorldHint`). Every input schema sets `additionalProperties: false`.

| Tool | Arguments (required in **bold**) | REST route |
|---|---|---|
| `search_characters` | **`name`**, `world`, `dc`, `page` | `/api/characters` |
| `get_character` | **`id`**, `include` ⊆ `class_jobs`, `achievements`, `mounts`, `minions` | `/api/characters/{id}` |
| `get_character_class_jobs` | **`id`** | `/api/characters/{id}/class_jobs` |
| `get_character_achievements` | **`id`**, `page` | `/api/characters/{id}/achievements` |
| `get_character_mounts` | **`id`** | `/api/characters/{id}/mounts` |
| `get_character_minions` | **`id`** | `/api/characters/{id}/minions` |
| `search_free_companies` | **`name`**, `world`, `dc`, `page` | `/api/free_companies` |
| `get_free_company` | **`id`**, `include` ⊆ `members` | `/api/free_companies/{id}` |
| `get_free_company_members` | **`id`**, `page` | `/api/free_companies/{id}/members` |
| `search_linkshells` | **`name`**, `world`, `dc`, `page` | `/api/linkshells` |
| `get_linkshell` | **`id`**, `page` (members) | `/api/linkshells/{id}` |
| `search_cwls` | **`name`**, `dc`, `page` | `/api/cwls` |
| `get_cwls` | **`id`**, `page` (members) | `/api/cwls/{id}` |
| `search_pvp_teams` | **`name`**, `dc`, `page` | `/api/pvp_teams` |
| `get_pvp_team` | **`id`** | `/api/pvp_teams/{id}` |

### Argument types

| Argument | JSON Schema |
|---|---|
| `id` (characters, free companies, linkshells) | `string`, pattern `^[1-9][0-9]{0,19}$`. A JSON integer is accepted too, but send a string: free company IDs exceed 2^53 |
| `id` (CWLS, PvP teams) | `string`, pattern `^[0-9A-Fa-f]{40}$` |
| `name` | `string`, 1–64 characters |
| `world`, `dc` | `string`, pattern `^[A-Za-z]{2,20}$`. Never send both |
| `page` | `integer`, 1–65535. Defaults to 1 |
| `include` | `array` of unique section names |

## Results

A successful call returns the API's JSON twice: as text in `content[0].text`, and parsed in `structuredContent`.

```json
{
  "content": [{ "type": "text", "text": "{\"items\":[…],\"pagination\":{…}}" }],
  "structuredContent": { "items": […], "pagination": { … } },
  "isError": false
}
```

A failed call is a tool error, not a JSON-RPC error. `isError` is `true`, and the text is the HTTP status followed by the API's error body:

```json
{ "content": [{ "type": "text", "text": "HTTP 404: {\"error\":\"not_found\",\"description\":\"not found on the Lodestone\"}" }], "isError": true }
```

Bad arguments, such as an unknown key, a missing `id` or a malformed value, are also tool errors. Their message names the argument.

JSON-RPC errors are reserved for protocol problems:

| Code | When |
|---|---|
| -32700 | Body is not JSON |
| -32600 | Not a JSON-RPC 2.0 request (e.g. `jsonrpc` isn't `"2.0"`) |
| -32601 | Unknown method |
| -32602 | Unknown tool name or malformed `params` |

Methods: `initialize`, `ping`, `tools/list`, `tools/call`. Notifications (no `id`) get `202 Accepted` and no body.

## Using the tools well

These tips are also in the server's `initialize` instructions and in the [agent skill](../skills/ruststone/SKILL.md).

1. **Search, then get.** Names aren't unique, so call `search_*` and pick the entry whose `name` and `world` match, then pass its `id` to `get_*`.
2. **Narrow searches.** Pass `world` when you know it, or `dc` otherwise. Not both.
3. **Bundle character sections.** Use one `get_character` call with `include: ["class_jobs", "mounts"]` instead of several separate calls. Those sections are fetched in parallel. Use `get_character_achievements` for pages after the first.
4. **Page through lists.** Follow `pagination.next` until it's `null`.
5. **Handle errors.**
   - `invalid_input`: fix the arguments.
   - `not_found` and `private`: final answers, so tell the user.
   - `rate_limited` and `maintenance`: wait before retrying.
   - `upstream_timeout` and `upstream_error`: retry once.
6. **Freshness.** Results are cached, for 30 minutes for profiles and 5 minutes for searches by default. Changes made in game show up after that.
