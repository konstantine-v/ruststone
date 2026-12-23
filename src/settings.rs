//! Typed application settings, read from the Worker's `vars`. Invalid values
//! are errors, so a bad deployment fails loudly.

use std::{num::NonZeroU64, str::FromStr, time::Duration};

use serde::Deserialize;
use url::Url;

use crate::lodestone::PageKind;

#[derive(Debug, Clone)]
pub struct Settings {
    pub lodestone: LodestoneSettings,
    pub cache_ttl_secs: CacheTtl,
    /// Entries kept per isolate. `0` disables the cache.
    pub cache_max_entries: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lodestone: LodestoneSettings::default(),
            cache_ttl_secs: CacheTtl::default(),
            cache_max_entries: 2000,
        }
    }
}

impl Settings {
    /// Reads `LODESTONE_REGION`, `LODESTONE_BASE_URL`, `LODESTONE_TIMEOUT_MS`,
    /// `CACHE_MAX_ENTRIES` and `CACHE_TTL_SECS` (a JSON object). Unset or
    /// empty variables keep their defaults.
    ///
    /// # Errors
    /// When a variable is set to an invalid value.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        fn set<T>(
            slot: &mut T,
            name: &str,
            raw: Option<String>,
            parse: impl FnOnce(&str) -> Result<T, String>,
        ) -> Result<(), String> {
            if let Some(raw) = raw.filter(|v| !v.is_empty()) {
                *slot = parse(&raw).map_err(|e| format!("invalid `{name}`: {e}"))?;
            }
            Ok(())
        }
        fn from_str<T: FromStr<Err: ToString>>(raw: &str) -> Result<T, String> {
            raw.parse().map_err(|e: T::Err| e.to_string())
        }

        let mut s = Self::default();
        let name = "LODESTONE_REGION";
        set(&mut s.lodestone.region, name, var(name), |raw| {
            serde_json::from_value(raw.into()).map_err(|e| e.to_string())
        })?;
        let name = "LODESTONE_BASE_URL";
        set(&mut s.lodestone.base_url, name, var(name), |raw| {
            from_str(raw).map(Some)
        })?;
        let name = "LODESTONE_TIMEOUT_MS";
        set(&mut s.lodestone.timeout_ms, name, var(name), from_str)?;
        let name = "CACHE_MAX_ENTRIES";
        set(&mut s.cache_max_entries, name, var(name), from_str)?;
        let name = "CACHE_TTL_SECS";
        set(&mut s.cache_ttl_secs, name, var(name), |raw| {
            serde_json::from_str(raw).map_err(|e| e.to_string())
        })?;
        Ok(s)
    }
}

#[derive(Debug, Clone)]
pub struct LodestoneSettings {
    pub region: Region,
    /// Overrides `https://{region}.finalfantasyxiv.com/lodestone/` (tests, proxies).
    pub base_url: Option<Url>,
    /// Upstream request timeout, in milliseconds. Zero is rejected.
    pub timeout_ms: NonZeroU64,
    pub user_agent_desktop: String,
    /// Lodestone only renders mount/minion lists for mobile clients.
    pub user_agent_mobile: String,
}

impl Default for LodestoneSettings {
    fn default() -> Self {
        // User agents mirror the vendored `assets/selectors/meta.json`.
        Self {
            region: Region::Na,
            base_url: None,
            timeout_ms: NonZeroU64::new(10_000).unwrap(),
            user_agent_desktop: "curl/7.73.0".into(),
            user_agent_mobile: "Mozilla/5.0 (iPhone; CPU OS 10_15_5 like Mac OS X) \
                                AppleWebKit/605.1.15 (KHTML, like Gecko) Version/12.1.1 \
                                Mobile/14E304 Safari/605.1.15"
                .into(),
        }
    }
}

impl LodestoneSettings {
    /// The Lodestone root every page path is joined onto (always ends in `/`).
    ///
    /// # Errors
    /// When `base_url` cannot be a base (e.g. `data:` URLs).
    pub fn base_url(&self) -> Result<Url, String> {
        let mut url = match &self.base_url {
            Some(url) => url.clone(),
            None => Url::parse(&format!(
                "https://{}.finalfantasyxiv.com/lodestone/",
                self.region.subdomain()
            ))
            .map_err(|e| e.to_string())?,
        };
        if url.cannot_be_a_base() {
            return Err(format!("lodestone base_url `{url}` cannot be a base URL"));
        }
        if !url.path().ends_with('/') {
            url.set_path(&format!("{}/", url.path()));
        }
        Ok(url)
    }

    #[must_use]
    pub const fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.get())
    }
}

/// Lodestone regional site. Determines both the host and the page language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    #[default]
    Na,
    Eu,
    Fr,
    De,
    Jp,
}

impl Region {
    #[must_use]
    pub const fn subdomain(self) -> &'static str {
        match self {
            Self::Na => "na",
            Self::Eu => "eu",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Jp => "jp",
        }
    }
}

/// Cache lifetime per page kind, in seconds. `0` disables caching for a kind.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CacheTtl {
    pub character: u64,
    pub class_jobs: u64,
    pub achievements: u64,
    pub mounts: u64,
    pub minions: u64,
    pub free_company: u64,
    pub members: u64,
    pub linkshell: u64,
    pub pvp_team: u64,
    pub search: u64,
}

impl Default for CacheTtl {
    fn default() -> Self {
        Self {
            character: 1800,
            class_jobs: 1800,
            achievements: 3600,
            mounts: 3600,
            minions: 3600,
            free_company: 3600,
            members: 3600,
            linkshell: 3600,
            pvp_team: 3600,
            search: 300,
        }
    }
}

impl CacheTtl {
    #[must_use]
    pub const fn for_kind(&self, kind: PageKind) -> Duration {
        Duration::from_secs(match kind {
            PageKind::Character => self.character,
            PageKind::ClassJobs => self.class_jobs,
            PageKind::Achievements => self.achievements,
            PageKind::Mounts => self.mounts,
            PageKind::Minions => self.minions,
            PageKind::FreeCompany => self.free_company,
            PageKind::FreeCompanyMembers => self.members,
            PageKind::Linkshell | PageKind::CrossworldLinkshell => self.linkshell,
            PageKind::PvpTeam => self.pvp_team,
            PageKind::Search(_) => self.search,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(name: &str, value: &str) -> Result<Settings, String> {
        Settings::from_vars(|n| (n == name).then(|| value.to_owned()))
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let s = Settings::from_vars(|_| None).unwrap();
        assert_eq!(
            s.lodestone.base_url().unwrap().as_str(),
            "https://na.finalfantasyxiv.com/lodestone/"
        );
    }

    #[test]
    fn reads_variables() {
        let s = with("LODESTONE_REGION", "eu").unwrap();
        assert_eq!(s.lodestone.region, Region::Eu);
        let s = with("CACHE_TTL_SECS", r#"{"search":0}"#).unwrap();
        assert_eq!(
            (s.cache_ttl_secs.search, s.cache_ttl_secs.mounts),
            (0, 3600)
        );
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(with("LODESTONE_REGION", "mars").is_err());
        assert!(with("LODESTONE_TIMEOUT_MS", "0").is_err());
        assert!(with("CACHE_TTL_SECS", r#"{"serach":1}"#).is_err());
    }

    #[test]
    fn base_url_gets_trailing_slash() {
        let s = with("LODESTONE_BASE_URL", "http://127.0.0.1:1/x").unwrap();
        assert_eq!(
            s.lodestone.base_url().unwrap().as_str(),
            "http://127.0.0.1:1/x/"
        );
    }
}
