//! Search pages (`search/*.json`): one generic [`Search<E>`] page, one
//! [`SearchEntry`] impl per searchable kind.

use chrono::{DateTime, Utc};
use scraper::{ElementRef, Html};
use serde::{Deserialize, Serialize};
use url::Url;

use super::common::{Crest, CrestSels, IconName, Paged, World};
use crate::lodestone::{
    ids::{
        CharacterId, CwlsId, DataCenterName, FreeCompanyId, LinkshellId, PageNo, PvpTeamId,
        SearchName, WorldName,
    },
    page_url,
    selector::{PagedSel, Sel},
    Page, PageKind, ParseError, Selectors,
};

/// Query for searches that can be narrowed to a world or a data center
/// (characters, free companies, linkshells).
///
/// `world` and `dc` are mutually exclusive, and unknown keys are rejected, so
/// a typo is a 400 rather than a silently unfiltered search.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "RawSearchQuery")]
pub struct SearchQuery {
    pub name: SearchName,
    pub scope: Option<Scope>,
    pub page: PageNo,
}

/// Narrows a [`SearchQuery`] to one world or one data center.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    World(WorldName),
    Dc(DataCenterName),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSearchQuery {
    name: SearchName,
    world: Option<WorldName>,
    dc: Option<DataCenterName>,
    #[serde(default)]
    page: PageNo,
}

impl TryFrom<RawSearchQuery> for SearchQuery {
    type Error = &'static str;

    fn try_from(raw: RawSearchQuery) -> Result<Self, Self::Error> {
        let scope = match (raw.world, raw.dc) {
            (Some(_), Some(_)) => return Err("pass either `world` or `dc`, not both"),
            (Some(world), None) => Some(Scope::World(world)),
            (None, Some(dc)) => Some(Scope::Dc(dc)),
            (None, None) => None,
        };
        Ok(Self {
            name: raw.name,
            scope,
            page: raw.page,
        })
    }
}

/// Query for cross-world searches (CWLS, PvP teams), which can only be
/// narrowed to a data center. `world` is an unknown key here, so it is a 400.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DcSearchQuery {
    pub name: SearchName,
    pub dc: Option<DataCenterName>,
    #[serde(default)]
    pub page: PageNo,
}

/// What every search query contributes to the Lodestone URL.
pub trait SearchParams: Serialize + Send + 'static {
    fn name(&self) -> &SearchName;
    fn page(&self) -> PageNo;
    /// The Lodestone's own filter parameter, if any.
    fn filter(&self) -> Option<(&'static str, String)>;
}

impl SearchParams for SearchQuery {
    fn name(&self) -> &SearchName {
        &self.name
    }

    fn page(&self) -> PageNo {
        self.page
    }

    fn filter(&self) -> Option<(&'static str, String)> {
        Some(match self.scope.as_ref()? {
            Scope::World(world) => ("worldname", world.as_ref().to_owned()),
            Scope::Dc(dc) => ("worldname", format!("_dc_{}", dc.as_ref())),
        })
    }
}

impl SearchParams for DcSearchQuery {
    fn name(&self) -> &SearchName {
        &self.name
    }

    fn page(&self) -> PageNo {
        self.page
    }

    fn filter(&self) -> Option<(&'static str, String)> {
        Some(("dcname", self.dc.as_ref()?.as_ref().to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTarget {
    Character,
    FreeCompany,
    Linkshell,
    Cwls,
    PvpTeam,
}

impl SearchTarget {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Character => "search_character",
            Self::FreeCompany => "search_free_company",
            Self::Linkshell => "search_linkshell",
            Self::Cwls => "search_cwls",
            Self::PvpTeam => "search_pvp_team",
        }
    }

    const fn path(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::FreeCompany => "freecompany",
            Self::Linkshell => "linkshell",
            Self::Cwls => "crossworld_linkshell",
            Self::PvpTeam => "pvpteam",
        }
    }
}

/// One searchable kind: which selectors it uses and how an entry is read.
pub trait SearchEntry: Serialize + Sized + Send + 'static {
    const TARGET: SearchTarget;
    /// [`SearchQuery`], or [`DcSearchQuery`] for cross-world kinds.
    type Query: SearchParams;
    type Sels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels>;
    fn parse(sels: &Self::Sels, el: ElementRef<'_>) -> Option<Self>;
}

/// One page of search results. The entry type selects the Lodestone search.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Search<E>(pub Paged<E>);

impl<E: SearchEntry> Page for Search<E> {
    const KIND: PageKind = PageKind::Search(E::TARGET);
    type Request = E::Query;

    fn url(base: &Url, q: &E::Query) -> Url {
        let mut url = page_url(base, [E::TARGET.path()]);
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", q.name().as_ref());
            if let Some((key, value)) = q.filter() {
                pairs.append_pair(key, &value);
            }
            pairs.append_pair("page", &q.page().to_string());
        }
        url
    }

    fn parse(doc: &Html, sel: &Selectors, _q: &E::Query) -> Result<Self, ParseError> {
        Ok(Self(E::sels(sel).parse(doc, E::parse)))
    }
}

/// Selectors for every search kind.
#[derive(Debug)]
pub struct SearchSels {
    pub character: PagedSel<CharacterEntrySels>,
    pub free_company: PagedSel<FreeCompanyEntrySels>,
    pub linkshell: PagedSel<LinkshellEntrySels>,
    pub cwls: PagedSel<CwlsEntrySels>,
    pub pvp_team: PagedSel<PvpTeamEntrySels>,
}

// ----- characters -----

#[derive(Debug, Serialize)]
pub struct CharacterEntry {
    pub id: CharacterId,
    pub name: String,
    pub avatar: Option<Url>,
    pub world: Option<World>,
    pub lang: Option<String>,
    pub gc_rank: Option<IconName>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct CharacterEntrySels {
    avatar: Sel,
    id: Sel,
    lang: Sel,
    name: Sel,
    rank: Sel,
    rank_icon: Sel,
    server: Sel,
}

impl SearchEntry for CharacterEntry {
    const TARGET: SearchTarget = SearchTarget::Character;
    type Query = SearchQuery;
    type Sels = CharacterEntrySels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels> {
        &sel.search.character
    }

    fn parse(s: &Self::Sels, el: ElementRef<'_>) -> Option<Self> {
        Some(Self {
            id: CharacterId::new(s.id.capture_num(el, "ID")?),
            name: s.name.text(el)?,
            avatar: s.avatar.url(el),
            world: World::parse(&s.server, el),
            lang: s.lang.text(el),
            gc_rank: s.rank.capture(el, "RankName").map(|name| IconName {
                name,
                icon: s.rank_icon.url(el),
            }),
        })
    }
}

// ----- free companies -----

#[derive(Debug, Serialize)]
pub struct FreeCompanyEntry {
    pub id: FreeCompanyId,
    pub name: String,
    pub world: Option<World>,
    pub crest: Crest,
    pub grand_company: Option<String>,
    pub active: Option<String>,
    pub active_members: Option<u16>,
    pub recruitment: Option<String>,
    pub estate: Option<String>,
    pub formed: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct FreeCompanyEntrySels {
    crest_layers: CrestSels,
    id: Sel,
    grand_company: Sel,
    name: Sel,
    server: Sel,
    active: Sel,
    active_members: Sel,
    recruitment_open: Sel,
    estate_built: Sel,
    formed: Sel,
}

impl SearchEntry for FreeCompanyEntry {
    const TARGET: SearchTarget = SearchTarget::FreeCompany;
    type Query = SearchQuery;
    type Sels = FreeCompanyEntrySels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels> {
        &sel.search.free_company
    }

    fn parse(s: &Self::Sels, el: ElementRef<'_>) -> Option<Self> {
        Some(Self {
            id: FreeCompanyId::new(s.id.capture_num(el, "ID")?),
            name: s.name.text(el)?,
            world: World::parse(&s.server, el),
            crest: s.crest_layers.parse(el),
            grand_company: s.grand_company.text(el),
            active: s.active.capture(el, "State"),
            active_members: s.active_members.num(el),
            recruitment: s.recruitment_open.capture(el, "State"),
            estate: s.estate_built.text(el),
            formed: s.formed.timestamp(el),
        })
    }
}

// ----- linkshells -----

#[derive(Debug, Serialize)]
pub struct LinkshellEntry {
    pub id: LinkshellId,
    pub name: String,
    pub world: Option<World>,
    pub active_members: Option<u16>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct LinkshellEntrySels {
    id: Sel,
    name: Sel,
    server: Sel,
    active_members: Sel,
}

impl SearchEntry for LinkshellEntry {
    const TARGET: SearchTarget = SearchTarget::Linkshell;
    type Query = SearchQuery;
    type Sels = LinkshellEntrySels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels> {
        &sel.search.linkshell
    }

    fn parse(s: &Self::Sels, el: ElementRef<'_>) -> Option<Self> {
        Some(Self {
            id: LinkshellId::new(s.id.capture_num(el, "ID")?),
            name: s.name.text(el)?,
            world: World::parse(&s.server, el),
            active_members: s.active_members.num(el),
        })
    }
}

// ----- cross-world linkshells -----

#[derive(Debug, Serialize)]
pub struct CwlsEntry {
    pub id: CwlsId,
    pub name: String,
    pub data_center: Option<String>,
    pub active_members: Option<u16>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct CwlsEntrySels {
    id: Sel,
    name: Sel,
    dc: Sel,
    active_members: Sel,
}

impl SearchEntry for CwlsEntry {
    const TARGET: SearchTarget = SearchTarget::Cwls;
    type Query = DcSearchQuery;
    type Sels = CwlsEntrySels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels> {
        &sel.search.cwls
    }

    fn parse(s: &Self::Sels, el: ElementRef<'_>) -> Option<Self> {
        Some(Self {
            id: CwlsId::try_from(s.id.capture(el, "ID")?).ok()?,
            name: s.name.text(el)?,
            data_center: s.dc.text(el),
            active_members: s.active_members.num(el),
        })
    }
}

// ----- PvP teams -----

#[derive(Debug, Serialize)]
pub struct PvpTeamEntry {
    pub id: PvpTeamId,
    pub name: String,
    pub data_center: Option<String>,
    pub crest: Crest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct PvpTeamEntrySels {
    crest_layers: CrestSels,
    id: Sel,
    name: Sel,
    dc: Sel,
}

impl SearchEntry for PvpTeamEntry {
    const TARGET: SearchTarget = SearchTarget::PvpTeam;
    type Query = DcSearchQuery;
    type Sels = PvpTeamEntrySels;

    fn sels(sel: &Selectors) -> &PagedSel<Self::Sels> {
        &sel.search.pvp_team
    }

    fn parse(s: &Self::Sels, el: ElementRef<'_>) -> Option<Self> {
        Some(Self {
            id: PvpTeamId::try_from(s.id.capture(el, "ID")?).ok()?,
            name: s.name.text(el)?,
            data_center: s.dc.text(el),
            crest: s.crest_layers.parse(el),
        })
    }
}
