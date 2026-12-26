//! Cứu Truyện (JSON API, pages cut into shuffled strips). Port of `site/vi/CuuTruyenParser.kt`.
//!
//! Upstream sends Kotatsu's own User-Agent; the site also answers the default one.

use percent_encoding::percent_decode_str;

use crate::sites::prelude::*;
use crate::util::bitmap::{self, Bitmap, Rect};
use crate::util::crypto::base64_decode;

pub static SOURCE: SourceInfo = SourceInfo::new("CUUTRUYEN", "Cứu Truyện", "vi");

const DOMAINS: &[&str] = &[
    "cuutruyen.net",
    "nettrom.com",
    "hetcuutruyen.net",
    "cuutruyen5c844.site",
];
const PAGE_SIZE: usize = 24;
const API: &str = "/api/v2";
const DESKTOP_COVER: &str = "cover_url";
const MOBILE_COVER: &str = "cover_mobile_url";
/// Marks scrambled pages: the strip order follows it in the URL fragment.
const DRM_DATA_KEY: &str = "drm_data=";
const DECRYPTION_KEY: &[u8] = b"3141592653589793";

pub struct CuuTruyen {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    cover_key: ConfigKey,
}

impl CuuTruyen {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSSXXX", "en"),
            cover_key: ConfigKey::PreferredImageServer {
                presets: &[
                    (Some(DESKTOP_COVER), "Ảnh bìa chất lượng cao (Desktop)"),
                    (Some(MOBILE_COVER), "Ảnh bìa chất lượng thấp (Mobile)"),
                ],
                default: Some(DESKTOP_COVER),
            },
        }
    }

    fn list_url(page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        // The API returns nothing when both states are asked for.
        let state = one_or_err(&filter.states)?;
        let query = filter.query();
        if query.is_some() || !filter.tags.is_empty() || state.is_some() {
            // The search matches tag titles. The app passes keys, so look the title up.
            let mut tags: Vec<String> = filter
                .tags
                .iter()
                .map(|t| {
                    let known = TAGS.iter().find(|(_, key)| *key == t.key);
                    known.map_or(t.title.as_str(), |(title, _)| title).to_lowercase()
                })
                .collect();
            match state {
                Some(MangaState::Ongoing) => tags.push("đang tiến hành".into()),
                Some(MangaState::Finished) => tags.push("đã hoàn thành".into()),
                _ => {}
            }
            let tags: Vec<_> = tags
                .iter()
                .map(|t| format!("\"{}\"", t.replace(' ', "+")))
                .collect();
            return Ok(format!(
                "{API}/mangas/search?q={}&tags={}&page={page}&per_page={PAGE_SIZE}",
                url_encoded(query.unwrap_or_default()),
                tags.join("+AND+"),
            ));
        }
        let path = match order {
            SortOrder::Popularity => "mangas/top?duration=all&",
            SortOrder::PopularityWeek => "mangas/top?duration=week&",
            SortOrder::PopularityMonth => "mangas/top?duration=month&",
            SortOrder::Newest => "home_a?",
            _ => "mangas/recently_updated?",
        };
        Ok(format!("{API}/{path}page={page}&per_page={PAGE_SIZE}"))
    }

    fn parse_list(&self, json: &Value) -> Result<Vec<Manga>> {
        let data = &json["data"];
        let items = data
            .as_array()
            .or_else(|| data.arr("new_chapter_mangas"))
            .or_else(|| data.arr("mangas"))
            .ok_or_else(|| Error::parse("No list in the answer", self.domain()))?;
        let cover = self.base.config().get(&self.cover_key);
        let cover = cover.as_deref().unwrap_or(DESKTOP_COVER);
        items
            .iter()
            .map(|jo| {
                let id = self.id_of(jo)?;
                Ok(Manga {
                    id: self.base.uid_from_id(id),
                    public_url: format!("https://truycapcuutruyen.pages.dev/mangas/{id}"),
                    large_cover_url: jo.str_or_null(DESKTOP_COVER),
                    authors: jo.str_or_null("author_name").into_iter().collect(),
                    ..self.base.manga(
                        &format!("{API}/mangas/{id}"),
                        jo.str_or_null("name").unwrap_or_default(),
                        jo.str_or_null(cover),
                    )
                })
            })
            .collect()
    }

    fn id_of(&self, jo: &Value) -> Result<i64> {
        jo["id"]
            .as_i64()
            .ok_or_else(|| Error::parse("Entry without id", self.domain()))
    }

    fn parse_details(&self, manga: &Manga, json: &Value, chapters: &Value) -> Result<Manga> {
        let json = &json["data"];
        let names = |key| json.arr(key).into_iter().flatten();
        let tags: Vec<MangaTag> = names("tags")
            .map(|t| {
                self.base.tag(
                    t.str_or_null("slug").unwrap_or_default(),
                    to_title_case(&t.str_or_null("name").unwrap_or_default()),
                )
            })
            .collect();
        let title = json.str_or_null("name").unwrap_or_else(|| manga.title.clone());
        let team = json["team"].str_or_null("name");
        let chapters = chapters["data"]
            .as_array()
            .ok_or_else(|| Error::parse("No chapters in the answer", self.domain()))?;
        Ok(Manga {
            alt_titles: names("titles")
                .filter_map(|t| t.str_or_null("name"))
                .filter(|t| *t != title)
                .collect(),
            content_rating: Some(if json.bool_or("is_nsfw", false) {
                ContentRating::Adult
            } else {
                ContentRating::Safe
            }),
            authors: json["author"]
                .str_or_null("name")
                .and_then(|a| non_empty(Some(substring_before(&a, ",").to_owned())))
                .into_iter()
                .collect(),
            description: json.str_or_null("full_description"),
            state: Some(if tags.iter().any(|t| t.key == "da-hoan-thanh") {
                MangaState::Finished
            } else {
                // Most titles are ongoing without being marked so.
                MangaState::Ongoing
            }),
            tags: tags
                .into_iter()
                .filter(|t| t.key != "da-hoan-thanh" && t.key != "dang-tien-hanh")
                .collect(),
            chapters: Some(map_chapters(chapters, true, |_, jo| {
                let id = self.id_of(jo)?;
                Ok(Some(MangaChapter {
                    id: self.base.uid_from_id(id),
                    scanlator: team.clone(),
                    upload_date: self
                        .date_format
                        .parse_safe(jo.str_or_null("created_at").as_deref()),
                    ..self.base.chapter(
                        &format!("{API}/chapters/{id}"),
                        jo.str_or_null("name"),
                        jo.float_or("number", 0.0),
                    )
                }))
            })?),
            title,
            ..manga.clone()
        })
    }

    fn parse_pages(&self, json: &Value) -> Result<Vec<MangaPage>> {
        json["data"]
            .arr("pages")
            .into_iter()
            .flatten()
            .map(|jo| {
                let mut url = jo
                    .str_or_null("image_url")
                    .ok_or_else(|| Error::parse("Page without image", self.domain()))?;
                if let Some(drm) = jo.str_or_null("drm_data") {
                    // The value is wrapped base64; OkHttp escapes the line breaks like this.
                    url = format!("{url}#{DRM_DATA_KEY}{}", drm.replace('\n', "%0A"));
                }
                Ok(MangaPage {
                    id: self.base.uid_from_id(self.id_of(jo)?),
                    ..self.base.page(url)
                })
            })
            .collect()
    }
}

/// `#v4|<target y>-<height>|...`: the strips in the order they have in the file.
fn parse_strips(drm: &str) -> Result<Vec<(u32, u32)>> {
    let invalid = || Error::Image("invalid page scrambling data".into());
    let text: String = percent_decode_str(drm)
        .decode_utf8_lossy()
        .split_whitespace()
        .collect();
    let bytes: Vec<u8> = base64_decode(&text)?
        .iter()
        .zip(DECRYPTION_KEY.iter().cycle())
        .map(|(b, k)| b ^ k)
        .collect();
    let text = String::from_utf8(bytes).map_err(|_| invalid())?;
    text.strip_prefix("#v4|")
        .ok_or_else(invalid)?
        .split('|')
        .map(|strip| {
            let (y, height) = strip.split_once('-').ok_or_else(invalid)?;
            Ok((
                y.parse().map_err(|_| invalid())?,
                height.parse().map_err(|_| invalid())?,
            ))
        })
        .collect()
}

#[async_trait]
impl MangaParser for CuuTruyen {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::PopularityWeek,
            SortOrder::PopularityMonth,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.cover_key.clone()]
    }

    /// Deviation: upstream turns every failure into an empty list; here it is reported.
    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.base.get_json(&Self::list_url(page, order, filter)?).await?;
        let list = self.parse_list(&json)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let chapters_url = format!("{}/chapters", manga.url);
        let (json, chapters) =
            futures::try_join!(self.base.get_json(&manga.url), self.base.get_json(&chapters_url))?;
        self.parse_details(manga, &json, &chapters)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_json(&chapter.url).await?)
    }

    fn redraw_image(&self, url: &str, bytes: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some((_, drm)) = url.split_once(DRM_DATA_KEY) else {
            return Ok(None);
        };
        let strips = parse_strips(drm)?;
        bitmap::redraw(bytes, |image| {
            let mut out = Bitmap::new(image.width(), image.height());
            let mut source_y = 0;
            for (y, height) in strips {
                out.draw(image, Rect::new(0, source_y, image.width(), height), 0, y);
                source_y = source_y.saturating_add(height);
            }
            Ok(out)
        })
        .map(Some)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: static_tags(&self.base, TAGS),
            available_states: [MangaState::Ongoing, MangaState::Finished].into_iter().collect(),
            ..FilterOptions::default()
        })
    }
}

/// `(title, key)`; the site has no list of its own.
const TAGS: &[(&str, &str)] = &[
    ("School life", "school-life"),
    ("Nsfw", "nsfw"),
    ("Monster girls", "monster-girls"),
    ("Magic", "magic"),
    ("tình yêu không được đáp lại", "tinh-yeu-khong-duoc-dap-lai"),
    ("tình yêu thuần khiết", "tinh-yeu-thuan-khiet"),
    ("Khỏa thân", "khoa-than"),
    ("Gyaru", "gyaru"),
    ("4-Koma", "4-koma"),
    ("Manga", "manga"),
    ("Thể thao", "the-thao"),
    ("Hài hước", "hai-huoc"),
    ("Shounen", "shounen"),
    ("Học đường", "hoc-duong"),
    ("Chất lượng cao", "chat-luong-cao"),
    ("Comedy", "comedy"),
    ("Action", "action"),
    ("Horror", "horror"),
    ("Sci-fi", "sci-fi"),
    ("Aliens", "aliens"),
    ("Martial Arts", "martial-arts"),
    ("Military", "military"),
    ("Monsters", "monsters"),
    ("Supernatural", "supernatural"),
    ("Web Comic", "web-comic"),
    ("Phiêu lưu", "phieu-luu"),
    ("Hậu tận thế", "hau-tan-the"),
    ("Hành động", "hanh-dong"),
    ("Sinh tồn", "sinh-ton"),
    ("Du hành thời gian", "du-hanh-thoi-gian"),
    ("Khoa học", "khoa-hoc"),
    ("Tạm ngưng", "tam-ngung"),
    ("NSFW", "nsfw"),
    ("Bạo lực", "bao-luc"),
    ("Khoả thân", "khoa-than"),
    ("Bí ẩn", "bi-an"),
    ("Trinh thám", "trinh-tham"),
    ("Kinh dị", "kinh-di"),
    ("Máu me", "mau-me"),
    ("Tình dục", "tinh-duc"),
    ("Có màu", "co-mau"),
    ("Manhwa", "manhwa"),
    ("Webtoon", "webtoon"),
    ("Siêu nhiên", "sieu-nhien"),
    ("Fantasy", "fantasy"),
    ("Võ thuật", "vo-thuat"),
    ("Drama", "drama"),
    ("Hệ thống", "he-thong"),
    ("Lãng mạn", "lang-man"),
    ("Đời thường", "doi-thuong"),
    ("Công sở", "cong-so"),
    ("Sát thủ", "sat-thu"),
    ("Phép thuật", "phep-thuat"),
    ("Tội phạm", "toi-pham"),
    ("Seinen", "seinen"),
    ("Isekai", "isekai"),
    ("Chuyển sinh", "chuyen-sinh"),
    ("Harem", "harem"),
    ("Mecha", "mecha"),
    ("Trung cổ", "trung-co"),
    ("LGBT", "lgbt"),
    ("Yaoi", "yaoi"),
    ("Game", "game"),
    ("Bi kịch", "bi-kich"),
    ("Động vật", "dong-vat"),
    ("Tâm lý", "tam-ly"),
    ("Manhua", "manhua"),
    ("Nam biến nữ", "nam-bien-nu"),
    ("Romcom", "romcom"),
    ("Award Winning", "award-winning"),
    ("Oneshot", "oneshot"),
    ("Khoa học viễn tưởng", "khoa-hoc-vien-tuong"),
    ("Dark Fantasy", "dark-fantasy"),
    ("Zombie", "zombie"),
    ("Nam x Nam", "nam-x-nam"),
    ("Giật gân", "giat-gan"),
    ("Cảnh sát", "canh-sat"),
    ("NTR", "ntr"),
    ("Cooking", "cooking"),
    ("Ẩm thực", "am-thuc"),
    ("Ecchi", "ecchi"),
    ("Quái vật", "quai-vat"),
    ("Vampires", "vampires"),
    ("Nam giả nữ", "nam-gia-nu"),
    ("Yakuza", "yakuza"),
    ("Romance", "romance"),
    ("Sport", "sport"),
    ("Shoujo", "shoujo"),
    ("Ninja", "ninja"),
    ("Lịch sử", "lich-su"),
    ("Doujinshi", "doujinshi"),
    ("Databook", "databook"),
    ("Adventure", "adventure"),
    ("Y học", "y-hoc"),
    ("Miễn bản quyền", "mien-ban-quyen"),
    ("Josei", "josei"),
    ("Psychological", "psychological"),
    ("Anime", "anime"),
    ("Yuri", "yuri"),
    ("Yonkoma", "yonkoma"),
    ("Quân đội", "quan-doi"),
    ("Nữ giả nam", "nu-gia-nam"),
    ("Chính trị", "chinh-tri"),
    ("Tuyển tập", "tuyen-tap"),
    ("Tu tiên", "tu-tien"),
    ("Vô CP", "vo-cp"),
    ("Xuyên không", "xuyen-khong"),
    ("Việt Nam", "viet-nam"),
    ("Việt nam", "viet-nam"),
    ("Toán học", "toan-hoc"),
    ("Thiếu niên", "thieu-nien"),
    ("Tình yêu", "tinh-yeu"),
    ("Chính kịch", "chinh-kich"),
    ("Ngọt ngào", "ngot-ngao"),
    ("Wholesome", "wholesome"),
    ("Smut", "smut"),
    ("Gore", "gore"),
    ("School Life", "school-life"),
    ("Slice of Life", "slice-of-life"),
    ("Tragedy", "tragedy"),
    ("Mystery", "mystery"),
    ("Atlus", "atlus"),
    ("Sega", "sega"),
    ("RPG", "rpg"),
    ("Chuyển thể", "chuyen-the"),
    ("Historical", "historical"),
    ("Medical", "medical"),
    ("Ghosts", "ghosts"),
    ("Thriller", "thriller"),
    ("Animals", "animals"),
    ("Survival", "survival"),
    ("Samurai", "samurai"),
    ("Virtual Reality", "virtual-reality"),
    ("Video Games", "video-games"),
    ("Monster Girls", "monster-girls"),
    ("Adaption", "adaption"),
    ("Idol", "idol"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use crate::util::bitmap::testing::{bands, value_at};
    use crate::util::crypto::base64_encode;

    #[test]
    fn lists_details_and_pages() {
        let p = CuuTruyen::new(ctx());
        let filter = MangaListFilter {
            query: Some("a b".into()),
            tags: [p.base.tag("school-life", "school-life")].into_iter().collect(),
            states: [MangaState::Finished].into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(
            CuuTruyen::list_url(2, SortOrder::Updated, &filter).unwrap(),
            "/api/v2/mangas/search?q=a+b&tags=\"school+life\"+AND+\"đã+hoàn+thành\"&page=2&per_page=24"
        );
        assert_eq!(
            CuuTruyen::list_url(1, SortOrder::PopularityWeek, &MangaListFilter::default()).unwrap(),
            "/api/v2/mangas/top?duration=week&page=1&per_page=24"
        );
        let entry = serde_json::json!({"id": 7, "name": "One", "cover_url": "https://c.test/d.jpg", "cover_mobile_url": "https://c.test/m.jpg"});
        let list = p.parse_list(&serde_json::json!({"data": [entry]})).unwrap();
        assert_eq!(
            list,
            p.parse_list(&serde_json::json!({"data": {"new_chapter_mangas": [entry]}}))
                .unwrap()
        );
        assert_eq!(
            (list[0].url.as_str(), list[0].title.as_str()),
            ("/api/v2/mangas/7", "One")
        );

        let details = p
            .parse_details(
                &list[0],
                &serde_json::json!({"data": {"name": "One", "titles": [{"name": "One"}, {"name": "Uno"}], "author": {"name": "A, B"},
                    "team": {"name": "Team"}, "tags": [{"name": "manga", "slug": "manga"}, {"name": "x", "slug": "da-hoan-thanh"}]}}),
                &serde_json::json!({"data": [{"id": 9, "number": "2", "name": null, "created_at": "2026-12-25T15:39:01.685+07:00"}, {"id": 8, "number": "1.5"}]}),
            )
            .unwrap();
        assert_eq!(details.state, Some(MangaState::Finished));
        assert_eq!(details.tags.len(), 1);
        assert_eq!(details.alt_titles.iter().collect::<Vec<_>>(), ["Uno"]);
        let chapters = details.chapters.unwrap();
        assert_eq!((chapters[0].number, chapters[1].number), (1.5, 2.0));
        assert_eq!(chapters[1].upload_date, 1_798_187_941_685);

        let pages = p
            .parse_pages(&serde_json::json!({"data": {"pages": [
                {"id": 1, "image_url": "https://c.test/1.jpg", "drm_data": "QUJD\n"}, {"id": 2, "image_url": "https://c.test/2.jpg", "drm_data": null}]}}))
            .unwrap();
        assert_eq!(pages[0].url, "https://c.test/1.jpg#drm_data=QUJD%0A");
        assert_eq!(pages[1].url, "https://c.test/2.jpg");
    }

    #[test]
    fn puts_strips_back_in_place() {
        // Real value from the API.
        assert_eq!(
            parse_strips("EEcATQIMAhsNBEkJDAcUAgYBSAUACR8HAANJCBQGDANPAgQBGAgHBkkFBQgU%0ABgwD%0A")
                .unwrap()
                .len(),
            6
        );
        let drm: Vec<u8> = b"#v4|32-16|0-32"
            .iter()
            .zip(DECRYPTION_KEY.iter().cycle())
            .map(|(b, k)| b ^ k)
            .collect();
        let url = format!("https://c.test/1.jpg#drm_data={}%0A", base64_encode(&drm));
        let p = CuuTruyen::new(ctx());
        // The file starts with the 16 rows that belong at the bottom.
        let scrambled = bands(16, &[(16, 200), (32, 50)]);
        let image = Bitmap::decode(&p.redraw_image(&url, &scrambled).unwrap().unwrap()).unwrap();
        assert_eq!((value_at(&image, 8, 12), value_at(&image, 8, 40)), (50, 200));
        assert!(
            p.redraw_image("https://c.test/1.jpg", &scrambled)
                .unwrap()
                .is_none()
        );
    }
}
