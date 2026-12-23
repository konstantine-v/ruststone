//! Lodestone client: fetch → cache → parse, generic over [`Page`].
//!
//! Adding a page: vendor its selector file, add a field to
//! [`selectors::Selectors`], write a `pages/<name>.rs` that implements
//! [`Page`], and expose it from a controller.

pub mod error;
pub mod ids;
pub mod pages;
pub mod selector;
pub mod selectors;

use std::{fmt, future::Future, marker::PhantomData, pin::Pin, sync::Arc, time::Duration};

use axum::http::StatusCode;
use futures_util::future::try_join_all;
use scraper::Html;
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;
use url::Url;

pub use self::{
    error::{LodestoneError, ParseError},
    pages::search::SearchTarget,
    selectors::Selectors,
};
use crate::{cache::Cache, settings::Settings};

/// Upper bound on cached JSON; an isolate has 128 MB in total.
const CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Waits before retrying a rate-limited part of a page. Workers share their
/// outbound addresses, so the Lodestone now and then refuses a single request.
const PART_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_millis(750),
    Duration::from_millis(1500),
];

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// An upstream response: any status, body read to the end.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// Outbound HTTP. The Worker uses `fetch`; tests plug in their own.
pub trait Fetcher: Send + Sync + 'static {
    /// GETs `url`, following redirects, within `timeout`.
    fn get<'a>(
        &'a self,
        url: &'a Url,
        user_agent: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<Reply, LodestoneError>>;

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()>;
}

/// What a page is. Drives the cache key prefix, the TTL and the user agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Character,
    ClassJobs,
    Achievements,
    Mounts,
    Minions,
    FreeCompany,
    FreeCompanyMembers,
    Linkshell,
    CrossworldLinkshell,
    PvpTeam,
    Search(SearchTarget),
}

impl PageKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::ClassJobs => "class_jobs",
            Self::Achievements => "achievements",
            Self::Mounts => "mounts",
            Self::Minions => "minions",
            Self::FreeCompany => "free_company",
            Self::FreeCompanyMembers => "free_company_members",
            Self::Linkshell => "linkshell",
            Self::CrossworldLinkshell => "cwls",
            Self::PvpTeam => "pvp_team",
            Self::Search(target) => target.as_str(),
        }
    }

    /// Lodestone only renders these lists for mobile user agents.
    const fn wants_mobile(self) -> bool {
        matches!(self, Self::Mounts | Self::Minions)
    }
}

/// One kind of Lodestone page: where it lives and how to read it.
///
/// `Request` is the validated input (an ID, or an ID plus a page). `url`
/// builds the upstream URL. `parse` reads the HTML with [`Selectors`] and
/// returns [`ParseError::Missing`] when a field the page cannot exist
/// without is absent. Optional fields are `None` instead of an error.
pub trait Page: Serialize + Sized + Send + 'static {
    const KIND: PageKind;
    /// Everything that identifies one page; also serialised into the cache key.
    type Request: Serialize + Send + 'static;

    fn url(base: &Url, req: &Self::Request) -> Url;

    /// # Errors
    /// When a field the page cannot exist without is missing.
    fn parse(doc: &Html, sel: &Selectors, req: &Self::Request) -> Result<Self, ParseError>;

    /// Further documents this page loads lazily, fetched after [`Self::parse`].
    fn parts(&self, _base: &Url) -> Vec<Url> {
        Vec::new()
    }

    /// Adds the documents from [`Self::parts`], in the same order. A part the
    /// Lodestone answered with 404 is `None`.
    fn add_parts(&mut self, _parts: &[Option<String>], _sel: &Selectors) {}
}

/// The JSON of a parsed `P`, exactly as cached and served.
///
/// A cache hit is written straight to the response without being
/// deserialised. The type parameter keeps responses typed: a `Cached<P>` only
/// comes from [`Lodestone::fetch::<P>`].
pub struct Cached<P> {
    raw: Box<RawValue>,
    _page: PhantomData<fn() -> P>,
}

impl<P> Cached<P> {
    const fn new(raw: Box<RawValue>) -> Self {
        Self {
            raw,
            _page: PhantomData,
        }
    }

    /// Serializes a page that did not come from the Lodestone.
    pub(crate) fn of(page: &P) -> Result<Self, ParseError>
    where
        P: Serialize,
    {
        Ok(Self::new(serde_json::value::to_raw_value(page)?))
    }

    #[must_use]
    pub fn json(&self) -> &str {
        self.raw.get()
    }
}

impl<P> fmt::Debug for Cached<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Cached").field(&self.raw.get()).finish()
    }
}

impl<P> Serialize for Cached<P> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

/// Shared Lodestone client and router state. Cheap to clone.
#[derive(Clone)]
pub struct Lodestone(Arc<Inner>);

struct Inner {
    fetcher: Box<dyn Fetcher>,
    selectors: Selectors,
    settings: Settings,
    base: Url,
    cache: Cache,
}

impl Lodestone {
    /// # Errors
    /// When the base URL is invalid.
    pub fn new(
        settings: Settings,
        selectors: Selectors,
        fetcher: impl Fetcher,
    ) -> Result<Self, String> {
        Ok(Self(Arc::new(Inner {
            fetcher: Box::new(fetcher),
            selectors,
            base: settings.lodestone.base_url()?,
            cache: Cache::new(settings.cache_max_entries, CACHE_MAX_BYTES),
            settings,
        })))
    }

    /// Cache lifetime for a page kind (also used for `Cache-Control`).
    #[must_use]
    pub fn ttl(&self, kind: PageKind) -> Duration {
        self.0.settings.cache_ttl_secs.for_kind(kind)
    }

    /// Returns page `P` for `req` from the cache, or fetches, parses and
    /// caches it. Only successful parses are cached.
    ///
    /// # Errors
    /// See [`LodestoneError`].
    pub async fn fetch<P: Page>(&self, req: P::Request) -> Result<Cached<P>, LodestoneError> {
        let key = self.cache_key::<P>(&req)?;
        if let Some(raw) = self.0.cache.get(&key) {
            return Ok(Cached::new(raw));
        }

        let body = self.get_html(P::KIND, &P::url(&self.0.base, &req)).await?;
        // `Html` is not `Send`, so it must not live across an await.
        let mut page = P::parse(&Html::parse_document(&body), &self.0.selectors, &req)?;
        let urls = page.parts(&self.0.base);
        if !urls.is_empty() {
            let parts = try_join_all(urls.iter().map(|url| async move {
                match self.get_part(P::KIND, url).await {
                    Ok(body) => Ok(Some(body)),
                    Err(LodestoneError::NotFound) => Ok(None),
                    Err(e) => Err(e),
                }
            }))
            .await?;
            page.add_parts(&parts, &self.0.selectors);
        }
        let raw = serde_json::value::to_raw_value(&page).map_err(ParseError::from)?;
        self.0.cache.insert(key, raw.clone(), self.ttl(P::KIND));
        Ok(Cached::new(raw))
    }

    fn cache_key<P: Page>(&self, req: &P::Request) -> Result<String, ParseError> {
        let req = serde_json::to_string(req)?;
        let region = self.0.settings.lodestone.region.subdomain();
        Ok(format!("lodestone:{}:{region}:{req}", P::KIND.as_str()))
    }

    /// [`Self::get_html`], retried while rate limited. One page can have a
    /// dozen parts, and a single refusal would otherwise fail all of it.
    async fn get_part(&self, kind: PageKind, url: &Url) -> Result<String, LodestoneError> {
        for delay in PART_RETRY_DELAYS {
            match self.get_html(kind, url).await {
                Err(LodestoneError::RateLimited) => self.0.fetcher.sleep(delay).await,
                result => return result,
            }
        }
        self.get_html(kind, url).await
    }

    async fn get_html(&self, kind: PageKind, url: &Url) -> Result<String, LodestoneError> {
        let lodestone = &self.0.settings.lodestone;
        let user_agent = if kind.wants_mobile() {
            &lodestone.user_agent_mobile
        } else {
            &lodestone.user_agent_desktop
        };
        let reply = self
            .0
            .fetcher
            .get(url, user_agent, lodestone.timeout())
            .await?;
        let status = StatusCode::from_u16(reply.status)
            .map_err(|e| LodestoneError::Transport(e.to_string()))?;

        match status {
            s if s.is_success() => Ok(reply.body),
            StatusCode::NOT_FOUND => Err(LodestoneError::NotFound),
            StatusCode::FORBIDDEN => Err(LodestoneError::Private),
            StatusCode::TOO_MANY_REQUESTS => Err(LodestoneError::RateLimited),
            StatusCode::SERVICE_UNAVAILABLE => Err(LodestoneError::Maintenance),
            s => Err(LodestoneError::Upstream(s)),
        }
    }
}

/// `base` + percent-encoded `segments` + trailing `/`.
pub(crate) fn page_url<'a>(base: &Url, segments: impl IntoIterator<Item = &'a str>) -> Url {
    let mut url = base.clone();
    // `Settings::base_url` guarantees a base URL, so this cannot fail.
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(segments).push("");
    }
    url
}
