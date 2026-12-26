//! Hand-ported ("bespoke") sources, grouped like upstream's `site/<lang>` packages.

use std::sync::Arc;

use crate::registry::SourceEntry;

/// What nearly every hand-ported parser needs.
pub(crate) mod prelude {
    pub use std::sync::LazyLock;

    pub use async_trait::async_trait;
    pub use regex::Regex;
    pub use rustatsu_model::{
        ContentRating, ContentType, Demographic, FilterCapabilities, FilterOptions, Locale, Manga,
        MangaChapter, MangaListFilter, MangaPage, MangaState, MangaTag, OrderedSet, RATING_UNKNOWN,
        SortOrder, SourceInfo,
    };
    pub use serde_json::Value;

    pub use crate::base::ParserBase;
    pub use crate::config::ConfigKey;
    pub use crate::context::ParserContext;
    pub use crate::paginator::PagedState;
    pub use crate::parser::{AuthProvider, MangaParser};
    pub use crate::util::chapters::map_chapters;
    pub use crate::util::date::{DateFormat, Unit, relative_date, time_ago};
    pub use crate::util::html::{Document, Element, elements_text};
    pub use crate::util::json::JsonExt;
    pub use crate::util::url::{to_absolute_url, to_relative_url, url_encoded};
    pub use crate::util::{
        css_url, find_group, last_path_segment, non_empty, one_or_err, path_segment, substring_after,
        substring_after_last, substring_before, substring_before_last, to_title_case,
    };
    pub use crate::{Error, Result};

    /// `(title, key)` pairs of a hard-coded tag list.
    pub fn static_tags(base: &ParserBase, tags: &[(&str, &str)]) -> OrderedSet<MangaTag> {
        tags.iter().map(|(title, key)| base.tag(*key, *title)).collect()
    }
}

pub mod all {
    pub mod comick;
    pub mod hitomila;
    pub mod holoearth;
    pub mod imhentai;
    pub mod mangaball;
    pub mod mangadex;
    pub mod manhwa210;
    pub mod misskon;
    pub mod multporn;
    pub mod myreadingmanga;
    pub mod webtoons;
}

pub mod ar {
    pub mod rocksmanga;
}

pub mod en {
    pub mod asurascans;
    pub mod atsumoe;
    pub mod batcave;
    pub mod clonemanga;
    pub mod demonicscans;
    pub mod dynastyscans;
    pub mod flamecomics;
    pub mod hentalk;
    pub mod hotcomics;
    pub mod iken;
    pub mod kewnscans;
    pub mod magusmanga;
    pub mod mangak;
    pub mod mangakatana;
    pub mod mangapill;
    pub mod mangatown;
    pub mod manhwa18com;
    pub mod omegascans;
    pub mod readonepiece;
    pub mod weebcentral;
    pub mod xoxocomics;
}

pub mod es {
    pub mod anzmangashd;
    pub mod inmanga;
}

pub mod fr {
    pub mod furyosociety;
    pub mod mangamana;
    pub mod mangamoins;
    pub mod scantradunion;
}

pub mod id {
    pub mod hentaicrot;
    pub mod komikzoid;
    pub mod maidid;
}

pub mod ja {
    pub mod weloma;
}

pub mod pt {
    pub mod muitohentai;
}

pub mod ru {
    pub mod libsocial;
}

pub mod uk {
    pub mod hentaiukr;
    pub mod honeymanga;
}

pub mod vi {
    pub mod cuutruyen;
    pub mod kuroneko;
    pub mod mimihentai;
    pub mod sayhentai;
    pub mod truyengg;
    pub mod truyenqq;
}

pub mod zh {
    pub mod komiic;
    pub mod manhuagui;
    pub mod ykmh;
}

/// One [`SourceEntry`] per `module::Type` that has a `SOURCE` static next to it.
macro_rules! entries {
    ($($($module:ident)::+ => $parser:ident),+ $(,)?) => {
        vec![$(SourceEntry {
            info: &$($module)::+::SOURCE,
            factory: Arc::new(|ctx| Arc::new($($module)::+::$parser::new(ctx))),
        }),+]
    };
}

/// Every hand-ported source.
pub fn entries() -> Vec<SourceEntry> {
    let mut all = entries![
        all::comick => ComicK,
        all::mangadex => MangaDex,
        all::hitomila => HitomiLa,
        all::holoearth => HoloEarth,
        all::imhentai => ImHentai,
        all::manhwa210 => Manhwa210,
        all::misskon => Misskon,
        all::multporn => Multporn,
        all::myreadingmanga => MyReadingManga,
        ar::rocksmanga => RocksManga,
        en::asurascans => AsuraScans,
        en::atsumoe => AtsuMoe,
        en::batcave => BatCave,
        en::clonemanga => CloneManga,
        en::demonicscans => DemonicScans,
        en::dynastyscans => DynastyScans,
        en::flamecomics => FlameComics,
        en::magusmanga => MagusManga,
        en::hentalk => Hentalk,
        en::kewnscans => KewnScans,
        en::mangakatana => MangaKatana,
        en::mangapill => MangaPill,
        en::mangatown => MangaTown,
        en::manhwa18com => Manhwa18Com,
        en::omegascans => OmegaScans,
        en::readonepiece => ReadOnePiece,
        en::weebcentral => WeebCentral,
        en::xoxocomics => XoxoComics,
        es::anzmangashd => AnzMangasHd,
        es::inmanga => InManga,
        fr::furyosociety => FuryoSociety,
        fr::mangamana => MangaMana,
        fr::mangamoins => MangaMoins,
        fr::scantradunion => ScantradUnion,
        id::komikzoid => KomikzoId,
        id::maidid => MaidId,
        ja::weloma => Weloma,
        pt::muitohentai => MuitoHentai,
        uk::hentaiukr => HentaiUkr,
        uk::honeymanga => HoneyManga,
        vi::cuutruyen => CuuTruyen,
        vi::kuroneko => KuroNeko,
        vi::mimihentai => MimiHentai,
        vi::sayhentai => SayHentai,
        vi::truyengg => TruyenGG,
        vi::truyenqq => TruyenQQ,
        zh::komiic => Komiic,
        zh::manhuagui => Manhuagui,
        zh::ykmh => Ykmh,
    ];
    all.push(SourceEntry {
        info: &id::hentaicrot::HENTAICROT,
        factory: Arc::new(|ctx| Arc::new(id::hentaicrot::HentaiCrot::main_site(ctx))),
    });
    all.push(SourceEntry {
        info: &id::hentaicrot::PIXHENTAI,
        factory: Arc::new(|ctx| Arc::new(id::hentaicrot::HentaiCrot::pix_hentai(ctx))),
    });
    all.push(SourceEntry {
        info: &es::anzmangashd::READCOMICSONLINE,
        factory: Arc::new(|ctx| Arc::new(es::anzmangashd::AnzMangasHd::read_comics_online(ctx))),
    });
    all.push(SourceEntry {
        info: &ru::libsocial::MANGALIB,
        factory: Arc::new(|ctx| Arc::new(ru::libsocial::LibSocial::mangalib(ctx))),
    });
    all.push(SourceEntry {
        info: &ru::libsocial::YAOILIB,
        factory: Arc::new(|ctx| Arc::new(ru::libsocial::LibSocial::slashlib(ctx))),
    });
    all.push(SourceEntry {
        info: &id::maidid::SHIRO_DOUJIN,
        factory: Arc::new(|ctx| Arc::new(id::maidid::MaidId::shiro_doujin(ctx))),
    });
    all.extend(en::hotcomics::SOURCES.iter().map(|(info, domains)| SourceEntry {
        info,
        factory: Arc::new(move |ctx| Arc::new(en::hotcomics::HotComics::new(ctx, info, domains))),
    }));
    all.extend(en::iken::SOURCES.iter().map(|(info, domains)| SourceEntry {
        info,
        factory: Arc::new(move |ctx| Arc::new(en::iken::Iken::new(ctx, info, domains))),
    }));
    all.extend(en::mangak::SOURCES.iter().map(|(info, domains)| SourceEntry {
        info,
        factory: Arc::new(move |ctx| Arc::new(en::mangak::MangaK::new(ctx, info, domains))),
    }));
    all.extend(
        all::mangaball::SOURCES
            .iter()
            .map(|(info, languages)| SourceEntry {
                info,
                factory: Arc::new(move |ctx| Arc::new(all::mangaball::MangaBall::new(ctx, info, languages))),
            }),
    );
    all.extend(all::webtoons::SOURCES.iter().map(|info| SourceEntry {
        info,
        factory: Arc::new(move |ctx| Arc::new(all::webtoons::Webtoons::new(ctx, info))),
    }));
    all
}

/// Fixtures shared by the parsers' offline tests.
#[cfg(test)]
pub(crate) mod testing {
    use crate::context::ParserContext;
    use crate::util::html::Document;

    pub fn ctx() -> ParserContext {
        ParserContext::new(rustatsu_net::HttpClient::new().unwrap())
    }

    pub fn doc(html: &str) -> Document {
        Document::parse(html, url::Url::parse("https://site.test/page").unwrap())
    }
}
