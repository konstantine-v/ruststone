# REST API reference

Base URL: `http://localhost:5150` by default. All routes are `GET` and return `application/json`. See [README.md](README.md#conventions) for the conventions on nulls, IDs, enums and timestamps.

- [Routes](#routes)
- [Parameters](#parameters)
- [Errors](#errors)
- [Characters](#characters)
- [Free companies](#free-companies)
- [Linkshells, CWLS and PvP teams](#linkshells-cwls-and-pvp-teams)
- [Search](#search)
- [Shared shapes](#shared-shapes)

## Routes

| Route | Query parameters | Returns |
|---|---|---|
| `/api/characters` | `name`, `world` \| `dc`, `page` | [search page](#search) of [character entries](#search) |
| `/api/characters/{id}` | `include` | [`{ character, …sections }`](#get-apicharactersid) |
| `/api/characters/{id}/class_jobs` | — | [`ClassJobs`](#classjobs) |
| `/api/characters/{id}/achievements` | `page` | [`Achievements`](#achievements) |
| `/api/characters/{id}/mounts` | — | [`Collection`](#collection-mounts-minions) |
| `/api/characters/{id}/minions` | — | [`Collection`](#collection-mounts-minions) |
| `/api/free_companies` | `name`, `world` \| `dc`, `page` | search page of [free company entries](#search) |
| `/api/free_companies/{id}` | `include` | [`{ free_company, members? }`](#get-apifree_companiesid) |
| `/api/free_companies/{id}/members` | `page` | [`Paged<Member>`](#shared-shapes) |
| `/api/linkshells` | `name`, `world` \| `dc`, `page` | search page of [linkshell entries](#search) |
| `/api/linkshells/{id}` | `page` | [`Linkshell`](#linkshell) |
| `/api/cwls` | `name`, `dc`, `page` | search page of [CWLS entries](#search) |
| `/api/cwls/{id}` | `page` | [`Cwls`](#cwls) |
| `/api/pvp_teams` | `name`, `dc`, `page` | search page of [PvP team entries](#search) |
| `/api/pvp_teams/{id}` | — | [`PvpTeam`](#pvpteam) |

Plus `GET /_ping` and `GET /_readiness` for health checks, and `POST /mcp` (see [mcp.md](mcp.md)).

## Parameters

| Parameter | Type | Rules |
|---|---|---|
| `{id}` (character, free company, linkshell) | integer | 1 to 2^64−1. `0` and non-digits are 400 |
| `{id}` (CWLS, PvP team) | string | exactly 40 hex characters. Case-insensitive |
| `name` | string | required for searches. 1–64 characters after trimming, no control characters |
| `world` | string | 2–20 ASCII letters, e.g. `Gilgamesh` |
| `dc` | string | 2–20 ASCII letters, e.g. `Aether` |
| `page` | integer | 1–65535. Defaults to `1` |
| `include` | comma list | section names (see each route). Duplicates are ignored |

- `world` and `dc` are mutually exclusive. Passing both is a 400.
- CWLS and PvP teams are cross-world, so their searches take `dc` only. `world` there is a 400.
- Any query parameter a route doesn't list is a 400, so a typo like `?includes=` fails loudly.

## Errors

Every error has the same body:

```json
{ "error": "not_found", "description": "not found on the Lodestone" }
```

| Status | `error` | Meaning | What to do |
|---|---|---|---|
| 400 | `invalid_input` | A path or query value failed validation. `description` says which one | Fix the request |
| 403 | `private` | The player or group made this page private | Don't retry |
| 404 | `not_found` | No such ID on the Lodestone | Don't retry |
| 429 | `rate_limited` | The Lodestone is throttling Ruststone | Retry later, with backoff |
| 503 | `maintenance` | The Lodestone is under maintenance | Retry later |
| 504 | `upstream_timeout` | The Lodestone didn't answer in time | Retry |
| 502 | `upstream_error` | Another upstream failure | Retry |
| 500 | `parse_error` | The page didn't have a required field (selector drift) | Report it |

With `include=`, a section the Lodestone reports as private comes back as `null` and the request still succeeds. Any other failure in any section fails the whole response.

## Characters

### `GET /api/characters/{id}`

`include` accepts any of `class_jobs`, `achievements`, `mounts`, `minions`. Requested sections are fetched in parallel with the profile. `achievements` is the first page only.

```sh
curl -s 'localhost:5150/api/characters/12345678?include=class_jobs,mounts'
```

```jsonc
{
  "character": { /* Character */ },
  "class_jobs": { /* ClassJobs, or null if private */ },
  "mounts": { /* Collection, or null if private */ }
  // "achievements" and "minions" are absent: not requested
}
```

### `Character`

| Field | Type |
|---|---|
| `id` | integer |
| `name` | string |
| `title` | string \| null |
| `world` | [`World`](#shared-shapes) \| null |
| `race`, `tribe` | string \| null (localized) |
| `gender` | `"male"` \| `"female"` \| null |
| `nameday` | string \| null (as displayed) |
| `guardian_deity`, `city_state` | [`IconName`](#shared-shapes) \| null |
| `grand_company` | `{ name, rank }` \| null |
| `free_company` | `{ id, name, crest: Crest }` \| null |
| `pvp_team` | `{ id, name, crest: Crest }` \| null (`id` is a 40-hex string) |
| `bio` | string \| null (newlines preserved) |
| `avatar`, `portrait` | URL \| null |
| `active_class_job` | `{ icon: URL \| null, level: integer \| null }` |
| `attributes` | object, below |
| `gear` | object keyed by gear slot, below |

`attributes` has these keys, each an integer or null: `strength`, `dexterity`, `vitality`, `intelligence`, `mind`, `critical_hit_rate`, `determination`, `direct_hit_rate`, `defense`, `magic_defense`, `attack_power`, `skill_speed`, `attack_magic_potency`, `healing_magic_potency`, `spell_speed`, `tenacity`, `piety`, `hp` and `mp_gp_cp`. There is also `mp_gp_cp_parameter_name`, a string or null that says whether `mp_gp_cp` is MP, GP or CP.

`gear` keys are gear slots: `main_hand`, `off_hand`, `head`, `body`, `hands`, `waist`, `legs`, `feet`, `earrings`, `necklace`, `bracelets`, `ring1`, `ring2` and `soul_crystal`. A slot with nothing equipped is left out. Each value is:

| Field | Type |
|---|---|
| `name` | string |
| `db_id` | string \| null (Eorzea Database item ID) |
| `item_level` | integer \| null |
| `glamour` | `{ name, db_id }` \| null |
| `dye` | string \| null |
| `materia` | string[] |
| `crafter` | string \| null |
| `class_list` | string \| null (who can equip it, as displayed) |

### `ClassJobs`

`GET /api/characters/{id}/class_jobs`

```jsonc
{
  "jobs": [
    { "job": "paladin", "level": 90, "unlock_state": "Paladin", "exp": { "current": 1234, "max": 5000 } }
    // …one entry per class/job
  ],
  "bozja": { "name": "…", "level": 25, "mettle": 123456 },   // or null
  "eureka": { "name": "…", "level": 60, "exp": { "current": 0, "max": 0 } } // or null
}
```

- `level` is null when the class isn't unlocked. `exp` is null at the level cap or when it isn't shown.
- `unlock_state` is the class or job name as displayed. Seeing the job name rather than the base class name means the job is unlocked.
- `job` is one of: `paladin`, `warrior`, `dark_knight`, `gunbreaker`, `white_mage`, `scholar`, `astrologian`, `sage`, `monk`, `dragoon`, `ninja`, `samurai`, `reaper`, `viper`, `beastmaster`, `bard`, `machinist`, `dancer`, `black_mage`, `summoner`, `red_mage`, `pictomancer`, `blue_mage`, `carpenter`, `blacksmith`, `armorer`, `goldsmith`, `leatherworker`, `weaver`, `alchemist`, `culinarian`, `miner`, `botanist`, `fisher`.

### `Achievements`

`GET /api/characters/{id}/achievements?page=2`

```jsonc
{
  "points": 12345,         // integer | null
  "total": 1500,           // integer | null
  "items": [ { "id": 123, "name": "…", "unlocked_at": "2019-06-25T14:03:12Z" } ],
  "pagination": { "page": 2, "total_pages": 30, "next": 3, "prev": 1 }
}
```

Characters can hide their achievements, which gives a 403 (`private`).

### `Collection` (mounts, minions)

`GET /api/characters/{id}/mounts`, `GET /api/characters/{id}/minions`

```json
{ "total": 2, "items": [ { "name": "Company Chocobo", "icon": "https://…" } ] }
```

## Free companies

### `GET /api/free_companies/{id}`

`include=members` adds the first page of members.

```jsonc
{ "free_company": { /* FreeCompany */ }, "members": { /* Paged<Member>, or null */ } }
```

### `FreeCompany`

| Field | Type |
|---|---|
| `id` | integer (exceeds 2^53) |
| `name` | string |
| `tag` | string \| null |
| `slogan` | string \| null |
| `world` | [`World`](#shared-shapes) \| null |
| `crest` | [`Crest`](#shared-shapes) |
| `formed` | timestamp \| null |
| `grand_company` | `{ name, standing }` \| null |
| `rank` | integer \| null |
| `ranking` | `{ weekly: integer \| null, monthly: integer \| null }` |
| `active_state`, `recruitment` | string \| null (localized) |
| `active_member_count` | integer \| null |
| `estate` | `{ name, plot, greeting }` (each string \| null) \| null when there's no estate |
| `focus` | `Toggle[]`. `kind` is one of `rp`, `leveling`, `casual`, `hardcore`, `dungeons`, `guildhests`, `trials`, `raids`, `pvp`. `[]` when not specified |
| `seeking` | `Toggle[]`. `kind` is one of `tank`, `healer`, `dps`, `crafter`, `gatherer` |
| `reputation` | `{ grand_company: "maelstrom" \| "adders" \| "flames", name, rank, progress }[]`. `progress` is a percentage |

`Toggle` is `{ kind, name, icon: URL | null, enabled: boolean }`.

### `GET /api/free_companies/{id}/members?page=`

Returns a [`Paged<Member>`](#shared-shapes). `role` is the free company rank.

## Linkshells, CWLS and PvP teams

### `Linkshell`

`GET /api/linkshells/{id}?page=`. Here `page` is the page of the member list.

```jsonc
{ "id": 123, "name": "…", "members": { "items": [ /* Member */ ], "pagination": { /* … */ } } }
```

### `Cwls`

`GET /api/cwls/{id}?page=`

```jsonc
{ "id": "0123…abcd", "name": "…", "data_center": "Aether", "members": { "items": [], "pagination": {} } }
```

For linkshell and CWLS members, `role` is the linkshell rank, such as master or leader.

### `PvpTeam`

`GET /api/pvp_teams/{id}`. The member list isn't paginated.

```jsonc
{
  "id": "0123…abcd", "name": "…", "data_center": "Aether",
  "formed": "2020-01-01T00:00:00Z", "crest": { /* Crest */ },
  "members": [ /* Member, with `matches` set */ ]
}
```

## Search

```sh
curl -s 'localhost:5150/api/characters?name=Y%27shtola%20Rhul&world=Gilgamesh'
curl -s 'localhost:5150/api/free_companies?name=Seventh%20Heaven&dc=Aether&page=2'
curl -s 'localhost:5150/api/cwls?name=Raid&dc=Crystal'
```

Every search returns a `Paged<Entry>`, `{ "items": [Entry], "pagination": Pagination }`. No matches gives `items: []` and `total_pages: 0`, not a 404. The entry shape depends on the route:

| Route | Entry fields |
|---|---|
| `/api/characters` | `id`, `name`, `avatar`, `world`, `lang`, `gc_rank: IconName \| null` |
| `/api/free_companies` | `id`, `name`, `world`, `crest`, `grand_company`, `active`, `active_members`, `recruitment`, `estate`, `formed` |
| `/api/linkshells` | `id`, `name`, `world`, `active_members` |
| `/api/cwls` | `id` (hex), `name`, `data_center`, `active_members` |
| `/api/pvp_teams` | `id` (hex), `name`, `data_center`, `crest` |

The Lodestone matches names loosely, so check `name` (and `world`) on the results before picking an ID.

## Shared shapes

```jsonc
// Pagination
{ "page": 1, "total_pages": 3, "next": 2, "prev": null }

// Paged<T>
{ "items": [T], "pagination": Pagination }

// World
{ "name": "Gilgamesh", "data_center": "Aether" }

// IconName
{ "name": "…", "icon": "https://…" }          // icon may be null

// Crest: up to three stacked image layers
{ "bottom": "https://…", "middle": null, "top": "https://…" }

// Member
{
  "id": 123,                  // character ID
  "name": "…",
  "avatar": "https://…",
  "world": World,             // or null
  "gc_rank": IconName,        // grand company rank, or null
  "role": IconName,           // rank inside the group, or null
  "matches": 12               // PvP teams only, else null
}
```

To walk a list, request `page = pagination.next` until `next` is `null`.
