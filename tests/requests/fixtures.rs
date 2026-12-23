//! A stand-in Lodestone that serves minimal pages shaped to the vendored
//! selectors and records every hit.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use ruststone::lodestone::{BoxFuture, Fetcher, LodestoneError, Reply};
use url::Url;

pub const CHARACTER: &str = r#"<html><body>
<div class="frame__chara">
  <a class="frame__chara__link"></a>
  <div class="frame__chara__box">
    <p class="frame__chara__title">The Tester</p>
    <p class="frame__chara__name">Test Character</p>
    <p class="frame__chara__world"><i></i>Gilgamesh&nbsp;[Aether]</p>
  </div>
</div>
<div class="character__profile__data">
  <div class="character-block"><img src="x"><div class="character-block__box">
    <p class="character-block__title">Race/Clan/Gender</p>
    <p class="character-block__name">Au Ra<br>Raen / &#9792;</p>
  </div></div>
</div>
<div class="character__freecompany__name"><p>Free Company</p>
  <h4><a href="/lodestone/freecompany/9229142273877347144/">Test &amp; Co</a></h4>
</div>
<div class="character__selfintroduction">Hello<br>World</div>
</body></html>"#;

pub const CLASS_JOBS: &str = r#"<html><body>
<div class="character__content">
  <div></div>
  <div><div><h4>Tank</h4><ul>
    <li><div><img></div><div>90</div><div>Paladin</div><div>1,234 / 5,000</div></li>
  </ul></div></div>
</div>
</body></html>"#;

pub const MOUNTS: &str = r#"<html><body>
<div class="minion__sort__total"><span>2</span></div>
<ul>
  <li class="mount__list__item"><img class="mount__list__icon__image" src="https://img.example/1.png"><span class="mount__name">Company Chocobo</span></li>
  <li class="mount__list__item"><img class="mount__list__icon__image" src="https://img.example/2.png"><span class="mount__name">Magitek Armor</span></li>
</ul>
</body></html>"#;

/// What a desktop user agent gets for mounts: no list at all.
pub const MOUNTS_DESKTOP: &str = "<html><body><p>Please use a smartphone.</p></body></html>";

pub const CHARACTER_SEARCH: &str = r#"<html><body>
<div class="ldst__window">
  <div class="entry">
    <a class="entry__link" href="/lodestone/character/1/"></a>
    <p class="entry__name">Test Character</p>
    <p class="entry__world">Gilgamesh [Aether]</p>
  </div>
  <ul class="btn__pager"><li></li><li></li><li>Page 1 of 3</li><li><a href="?page=2"></a></li></ul>
</div>
</body></html>"#;

/// Three tooltips to load, plus facewear, which is not a gear slot.
pub const CHARACTER_WITH_GEAR: &str = r#"<html><body>
<div class="frame__chara">
  <a class="frame__chara__link"></a>
  <div class="frame__chara__box"><p class="frame__chara__name">Test Character</p></div>
</div>
<div class="icon-c--0 ic_reflection_box js__db_tooltip" data-lazy_load_url="/lodestone/character/5/equipment/tooltip/0"></div>
<div class="icon-c--3 ic_reflection_box js__db_tooltip" data-lazy_load_url="/lodestone/character/5/equipment/tooltip/3"></div>
<div class="icon-c--13 ic_reflection_box js__db_tooltip" data-lazy_load_url="/lodestone/character/5/equipment/tooltip/13"></div>
<div class="icon-c--glasses ic_reflection_box js__db_tooltip" data-lazy_load_url="/lodestone/character/5/equipment/tooltip/glasses"></div>
</body></html>"#;

pub const TOOLTIP_MAIN_HAND: &str = r#"
<div class="db-tooltip db-tooltip__wrapper item_detail_box"><div class="db-tooltip__l_main">
<h2 class="db-tooltip__item__name txt-rarity_rare">Fomalhaut</h2>
<div class="db-tooltip__item__mirage clearifx"><div class="db-tooltip__item__mirage__ic"></div><p>Mighty Thundershower<a href="/lodestone/playguide/db/item/c4b059e842e/" class="db-tooltip__item__mirage__btn"></a></p></div>
<div class="db-tooltip__bt_item_detail"><a href="/lodestone/playguide/db/item/da7ba7b94cd/"><img></a></div>
<div class="db-tooltip__item__level ">Item Level 430</div>
<div class="db-tooltip__item_equipment"><div class="db-tooltip__item_equipment__class">MCH</div><div class="db-tooltip__item_equipment__level">Lv. 80</div></div>
<ul class="db-tooltip__materia"><li><div class="socket">&nbsp;</div></li></ul>
</div></div>"#;

pub const TOOLTIP_BODY: &str = r#"
<div class="db-tooltip db-tooltip__wrapper item_detail_box"><div class="db-tooltip__l_main">
<h2 class="db-tooltip__item__name">Tester&#39;s Coat</h2>
<div class="db-tooltip__item__level ">Item Level 710</div>
<div class="list_1col eorzeadb_tooltip_mb10"><div class="stain">Dye 1: Undyed</div><div class="stain">Dye 2: <a href="/lodestone/playguide/db/item/873f9a66852/">Wine Red</a></div></div>
<ul class="db-tooltip__materia">
<li><div class="socket materia12"></div><div class="db-tooltip__materia__txt">Savage Might Materia XII<br><span class="db-tooltip__materia__txt--base">Determination +54</span></div></li>
<li><div class="socket materia10"></div><div class="db-tooltip__materia__txt">Savage Aim Materia X<br><span class="db-tooltip__materia__txt--base">Critical Hit +36</span></div></li>
</ul>
<div class="db-popup__inner"><div class="db-tooltip__info_text"><a href="/lodestone/character/9/">Crafty Tester</a></div></div>
</div></div>"#;

#[derive(Debug, Clone)]
pub struct Hit {
    pub path_and_query: String,
    pub user_agent: String,
}

#[derive(Clone, Default)]
pub struct Upstream(Arc<Mutex<Vec<Hit>>>);

impl Upstream {
    pub fn hits(&self) -> Vec<Hit> {
        self.0.lock().unwrap().clone()
    }

    pub fn count(&self, path: &str) -> usize {
        self.hits()
            .iter()
            .filter(|h| h.path_and_query.starts_with(path))
            .count()
    }
}

impl Fetcher for Upstream {
    fn get<'a>(
        &'a self,
        url: &'a Url,
        user_agent: &'a str,
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<Reply, LodestoneError>> {
        self.0.lock().unwrap().push(Hit {
            path_and_query: url[url::Position::BeforePath..].to_owned(),
            user_agent: user_agent.to_owned(),
        });
        let (mut status, mut body) = serve(url.path(), user_agent.contains("iPhone"));
        // Rate limited once, then fine.
        if url.path() == "/lodestone/character/5/equipment/tooltip/0" && self.count(url.path()) == 1
        {
            (status, body) = (429, "");
        }
        let body = body.to_owned();
        Box::pin(async move { Ok(Reply { status, body }) })
    }

    fn sleep(&self, _duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

fn serve(path: &str, mobile: bool) -> (u16, &'static str) {
    match path {
        "/lodestone/character/1/" | "/lodestone/character/3/" => (200, CHARACTER),
        "/lodestone/character/1/class_job/" => (200, CLASS_JOBS),
        "/lodestone/character/1/mount/" if mobile => (200, MOUNTS),
        "/lodestone/character/1/mount/" => (200, MOUNTS_DESKTOP),
        "/lodestone/character/3/class_job/" => (403, ""),
        "/lodestone/character/5/" | "/lodestone/character/6/" => (200, CHARACTER_WITH_GEAR),
        "/lodestone/character/5/equipment/tooltip/0" => (200, TOOLTIP_MAIN_HAND),
        "/lodestone/character/5/equipment/tooltip/3" => (200, TOOLTIP_BODY),
        "/lodestone/character/6/equipment/tooltip/3" => (429, ""),
        "/lodestone/character/4/" => (503, ""),
        "/lodestone/character/" => (200, CHARACTER_SEARCH),
        _ => (404, ""),
    }
}
