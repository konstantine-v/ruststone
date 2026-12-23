//! `character/{id}/`: profile and attributes (`profile/character.json` +
//! `attributes.json`), plus one lazy-loaded tooltip per equipped item
//! (`character/{id}/equipment/tooltip/{slot}`, `assets/gear_tooltip.json`).

use std::collections::BTreeMap;

use scraper::{ElementRef, Html};
use serde::{Deserialize, Serialize};
use url::Url;

use super::common::{Crest, CrestSels, IconName, IconNameSels, World};
use crate::lodestone::{
    ids::{CharacterId, FreeCompanyId, PvpTeamId},
    page_url,
    selector::Sel,
    Page, PageKind, ParseError, Selectors,
};

/// Profile, attributes, and gear parsed from one character page.
#[derive(Debug, Serialize)]
pub struct Character {
    pub id: CharacterId,
    pub name: String,
    pub title: Option<String>,
    pub world: Option<World>,
    pub race: Option<String>,
    pub tribe: Option<String>,
    pub gender: Option<Gender>,
    pub nameday: Option<String>,
    pub guardian_deity: Option<IconName>,
    pub city_state: Option<IconName>,
    pub grand_company: Option<GrandCompanyRank>,
    pub free_company: Option<FreeCompanyRef>,
    pub pvp_team: Option<PvpTeamRef>,
    pub bio: Option<String>,
    pub avatar: Option<Url>,
    pub portrait: Option<Url>,
    pub active_class_job: ActiveClassJob,
    pub attributes: Attributes,
    pub gear: BTreeMap<GearSlot, GearPiece>,
    /// Occupied slots, whose tooltips still have to be fetched.
    #[serde(skip)]
    slots: Vec<GearSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    fn from_symbol(s: &str) -> Option<Self> {
        match s {
            "♂" => Some(Self::Male),
            "♀" => Some(Self::Female),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct GrandCompanyRank {
    pub name: String,
    pub rank: String,
}

#[derive(Debug, Serialize)]
pub struct FreeCompanyRef {
    pub id: FreeCompanyId,
    pub name: Option<String>,
    pub crest: Crest,
}

#[derive(Debug, Serialize)]
pub struct PvpTeamRef {
    pub id: PvpTeamId,
    pub name: Option<String>,
    pub crest: Crest,
}

#[derive(Debug, Serialize)]
pub struct ActiveClassJob {
    pub icon: Option<Url>,
    pub level: Option<u8>,
}

/// Selectors for the character page, one field per vendored file.
#[derive(Debug)]
pub struct CharacterSels {
    pub profile: ProfileSels,
    pub attributes: AttributeSels,
    pub gear: GearSels,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct ProfileSels {
    active_classjob: Sel,
    active_classjob_level: Sel,
    avatar: Sel,
    bio: Sel,
    free_company: FreeCompanyRefSels,
    grand_company: Sel,
    guardian_deity: IconNameSels,
    name: Sel,
    nameday: Sel,
    portrait: Sel,
    pvp_team: PvpTeamRefSels,
    race_clan_gender: Sel,
    server: Sel,
    title: Sel,
    town: IconNameSels,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct FreeCompanyRefSels {
    id: Sel,
    name: Sel,
    icon_layers: CrestSels,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct PvpTeamRefSels {
    /// The team link: `href` carries the ID, the text is the name.
    name: Sel,
    icon_layers: CrestSels,
}

/// Declares the attribute selectors and output with one field list.
macro_rules! attributes {
    ($($field:ident),* $(,)?) => {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
        pub struct AttributeSels {
            $($field: Sel,)*
            mp_gp_cp_parameter_name: Sel,
        }

        #[derive(Debug, Serialize)]
        pub struct Attributes {
            $(pub $field: Option<u32>,)*
            /// Which resource `mp_gp_cp` is (MP, GP or CP).
            pub mp_gp_cp_parameter_name: Option<String>,
        }

        impl AttributeSels {
            fn parse(&self, scope: ElementRef<'_>) -> Attributes {
                Attributes {
                    $($field: self.$field.num(scope),)*
                    mp_gp_cp_parameter_name: self.mp_gp_cp_parameter_name.text(scope),
                }
            }
        }
    };
}

attributes!(
    strength,
    dexterity,
    vitality,
    intelligence,
    mind,
    critical_hit_rate,
    determination,
    direct_hit_rate,
    defense,
    magic_defense,
    attack_power,
    skill_speed,
    attack_magic_potency,
    healing_magic_potency,
    spell_speed,
    tenacity,
    piety,
    hp,
    mp_gp_cp,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GearSlot {
    MainHand,
    OffHand,
    Head,
    Body,
    Hands,
    Waist,
    Legs,
    Feet,
    Earrings,
    Necklace,
    Bracelets,
    Ring1,
    Ring2,
    SoulCrystal,
}

impl GearSlot {
    /// In Lodestone order: the index is the number in the tooltip URL.
    const ALL: [Self; 14] = [
        Self::MainHand,
        Self::OffHand,
        Self::Head,
        Self::Body,
        Self::Hands,
        Self::Waist,
        Self::Legs,
        Self::Feet,
        Self::Earrings,
        Self::Necklace,
        Self::Bracelets,
        Self::Ring1,
        Self::Ring2,
        Self::SoulCrystal,
    ];

    /// `…/equipment/tooltip/<n>` → slot. `None` for others (`glasses`).
    fn from_tooltip_url(url: &str) -> Option<Self> {
        let index: usize = url.rsplit('/').next()?.parse().ok()?;
        Self::ALL.get(index).copied()
    }
}

#[derive(Debug, Serialize)]
pub struct GearPiece {
    pub name: String,
    /// Eorzea Database item ID.
    pub db_id: Option<String>,
    pub item_level: Option<u16>,
    pub glamour: Option<Glamour>,
    /// First dye channel.
    pub dye: Option<String>,
    /// Second dye channel, on items that have one.
    pub dye_2: Option<String>,
    pub materia: Vec<String>,
    pub crafter: Option<String>,
    /// The classes/jobs that can equip the item, as displayed.
    pub class_list: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Glamour {
    pub name: String,
    pub db_id: Option<String>,
}

/// `SLOTS` is matched on the character page, the rest inside one tooltip.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct GearSels {
    slots: Sel,
    name: Sel,
    db_link: Sel,
    mirage_name: Sel,
    mirage_db_link: Sel,
    stain: Sel,
    #[serde(rename = "STAIN_2")]
    stain_2: Sel,
    materia: Sel,
    creator_name: Sel,
    class_list: Sel,
    item_level: Sel,
}

impl GearSels {
    fn occupied(&self, scope: ElementRef<'_>) -> Vec<GearSlot> {
        self.slots
            .all(scope)
            .filter_map(|el| el.value().attr("data-lazy_load_url"))
            .filter_map(GearSlot::from_tooltip_url)
            .collect()
    }

    fn parse(&self, scope: ElementRef<'_>) -> Option<GearPiece> {
        let db_id = |sel: &Sel| sel.text(scope).and_then(|href| db_id(&href));
        // `Name<br><span>Bonus</span>`: only the name is wanted.
        let materia = self
            .materia
            .all(scope)
            .filter_map(|el| el.text().next())
            .map(|name| name.trim().to_owned())
            .collect();

        Some(GearPiece {
            name: self.name.text(scope)?,
            db_id: db_id(&self.db_link),
            item_level: self.item_level.digits(scope),
            glamour: self.mirage_name.text(scope).map(|name| Glamour {
                name,
                db_id: db_id(&self.mirage_db_link),
            }),
            dye: self.stain.text(scope),
            dye_2: self.stain_2.text(scope),
            materia,
            crafter: self.creator_name.text(scope),
            class_list: self.class_list.text(scope),
        })
    }
}

/// `/lodestone/playguide/db/item/<id>/` → `<id>`.
fn db_id(href: &str) -> Option<String> {
    let rest = href.split("/db/item/").nth(1)?;
    let id = rest.split('/').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_owned())
}

impl Page for Character {
    const KIND: PageKind = PageKind::Character;
    type Request = CharacterId;

    fn url(base: &Url, id: &CharacterId) -> Url {
        page_url(base, ["character", &id.to_string()])
    }

    fn parse(doc: &Html, sel: &Selectors, id: &CharacterId) -> Result<Self, ParseError> {
        let s = doc.root_element();
        let p = &sel.character.profile;
        let rcg = p.race_clan_gender.captures(s);
        let rcg = |group| rcg.as_ref().and_then(|c| c.get(group));

        Ok(Self {
            id: *id,
            name: p.name.text(s).ok_or(ParseError::Missing("name"))?,
            title: p.title.text(s),
            world: World::parse(&p.server, s),
            race: rcg("Race"),
            tribe: rcg("Tribe"),
            gender: rcg("Gender").as_deref().and_then(Gender::from_symbol),
            nameday: p.nameday.text(s),
            guardian_deity: p.guardian_deity.parse(s),
            city_state: p.town.parse(s),
            grand_company: p.grand_company.captures(s).and_then(|c| {
                Some(GrandCompanyRank {
                    name: c.get("Name")?,
                    rank: c.get("Rank")?,
                })
            }),
            free_company: p
                .free_company
                .id
                .capture_num(s, "ID")
                .map(|fc_id| FreeCompanyRef {
                    id: FreeCompanyId::new(fc_id),
                    name: p.free_company.name.text(s),
                    crest: p.free_company.icon_layers.parse(s),
                }),
            pvp_team: p
                .pvp_team
                .name
                .capture(s, "ID")
                .and_then(|team| PvpTeamId::try_from(team).ok())
                .map(|team_id| PvpTeamRef {
                    id: team_id,
                    name: p.pvp_team.name.inner_text(s),
                    crest: p.pvp_team.icon_layers.parse(s),
                }),
            // An empty bio is rendered as a lone "-".
            bio: p.bio.text(s).filter(|b| b != "-"),
            avatar: p.avatar.url(s),
            portrait: p.portrait.url(s),
            active_class_job: ActiveClassJob {
                icon: p.active_classjob.url(s),
                level: p.active_classjob_level.capture_num(s, "Level"),
            },
            attributes: sel.character.attributes.parse(s),
            gear: BTreeMap::new(),
            slots: sel.character.gear.occupied(s),
        })
    }

    fn parts(&self, base: &Url) -> Vec<Url> {
        let id = self.id.to_string();
        self.slots
            .iter()
            .map(|slot| {
                let index = (*slot as usize).to_string();
                let mut url = page_url(base, ["character", &id, "equipment", "tooltip", &index]);
                // Unlike pages, tooltips have no trailing slash.
                if let Ok(mut path) = url.path_segments_mut() {
                    path.pop_if_empty();
                }
                url
            })
            .collect()
    }

    fn add_parts(&mut self, parts: &[Option<String>], sel: &Selectors) {
        for (slot, html) in self.slots.iter().zip(parts) {
            let piece = html.as_ref().and_then(|html| {
                let doc = Html::parse_document(html);
                sel.character.gear.parse(doc.root_element())
            });
            if let Some(piece) = piece {
                self.gear.insert(*slot, piece);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_urls_map_to_slots() {
        let slot = |n| {
            GearSlot::from_tooltip_url(&format!("/lodestone/character/1/equipment/tooltip/{n}"))
        };
        assert_eq!(slot("0"), Some(GearSlot::MainHand));
        assert_eq!(slot("13"), Some(GearSlot::SoulCrystal));
        assert_eq!(slot("14"), None);
        assert_eq!(slot("glasses"), None);
        for (index, slot) in GearSlot::ALL.iter().enumerate() {
            assert_eq!(*slot as usize, index);
        }
    }

    #[test]
    fn extracts_db_ids() {
        assert_eq!(
            db_id("/lodestone/playguide/db/item/4a1b2c3d4e5/").as_deref(),
            Some("4a1b2c3d4e5")
        );
        assert_eq!(db_id("/lodestone/character/1/"), None);
    }
}
