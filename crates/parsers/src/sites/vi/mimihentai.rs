//! MimiHentai. Port of `site/vi/MimiHentai.kt`: a JSON API whose page images arrive as
//! shuffled 3x3 tiles, with the order in the address fragment.
//!
//! Upstream sends the name "Kotatsu" here; this app keeps its own default.

use std::collections::HashMap;

use crate::sites::prelude::*;
use crate::util::bitmap::{self, Bitmap, Rect};
use crate::util::crypto;

pub static SOURCE: SourceInfo =
    SourceInfo::new("MIMIHENTAI", "MimiHentai", "vi").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["mimihentai.com", "hentaihvn.com"];
const API: &str = "api/v2/manga";
const GT: &str = "gt=";

pub struct MimiHentai {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MimiHentai {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::with_first_page(18, 0),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSSSSS", "en"),
        }
    }

    fn list_url(page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let author = filter.author.as_deref().filter(|a| !a.is_empty());
        let mut url = format!("/{API}");
        let search = filter.query().is_some() || author.is_some() || !filter.tags.is_empty();
        if search {
            url += &format!("/advance-search?page={page}&max=18");
            if let Some(q) = filter.query() {
                url += &format!("&name={}", url_encoded(q));
            }
            if let Some(author) = author {
                url += &format!("&author={}", url_encoded(author));
            }
            if !filter.tags.is_empty() {
                url += &format!("&genre={}", keys(&filter.tags));
            }
        } else {
            url += &match order {
                SortOrder::PopularityWeek => format!("/top-manga?page={page}&timeType=1&limit=18"),
                SortOrder::PopularityMonth => format!("/top-manga?page={page}&timeType=2&limit=18"),
                _ => format!("/tatcatruyen?page={page}&sort={}", sort_key(order)),
            };
        }
        if !filter.tags_exclude.is_empty() {
            url += &format!("&ex={}", keys(&filter.tags_exclude));
        }
        if search {
            url += &format!("&sort={}", sort_key(order));
        }
        url
    }

    /// The top list is a bare array, the others wrap it in `data`.
    fn parse_list(&self, json: &Value) -> Result<Vec<Manga>> {
        json.as_array()
            .or_else(|| json.arr("data"))
            .ok_or_else(|| self.missing("data"))?
            .iter()
            .map(|item| {
                let id = self.id_of(item)?;
                Ok(Manga {
                    id: self.base.uid_from_id(id),
                    public_url: format!("https://{}/g/{id}", self.domain()),
                    alt_titles: item
                        .arr("differentNames")
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .collect(),
                    description: item.str_or_null("description"),
                    authors: item
                        .arr("authors")
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.str_or_null("name"))
                        .collect(),
                    tags: self.parse_tags(item.arr("genres"), str::to_owned),
                    ..self.base.manga(
                        &format!("/{API}/info/{id}"),
                        item.str_or_null("title")
                            .unwrap_or_else(|| "Web chưa đặt tên".into()),
                        item.str_or_null("coverUrl"),
                    )
                })
            })
            .collect()
    }

    fn parse_tags(&self, genres: Option<&Vec<Value>>, title: fn(&str) -> String) -> OrderedSet<MangaTag> {
        genres
            .into_iter()
            .flatten()
            .filter_map(|g| {
                Some(
                    self.base
                        .tag(g.str_or_null("id")?, title(&g.str_or_null("name")?)),
                )
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, json: &Value, chapters: &Value) -> Result<Manga> {
        let uploader = json.field("uploader").and_then(|u| u.str_or_null("displayName"));
        let mut chapters = chapters
            .as_array()
            .ok_or_else(|| self.missing("chapters"))?
            .iter()
            .map(|c| {
                let id = self.id_of(c)?;
                Ok(MangaChapter {
                    id: self.base.uid_from_id(id),
                    scanlator: uploader.clone(),
                    upload_date: self.date_format.parse_safe(c.str_or_null("createdAt").as_deref()),
                    ..self.base.chapter(
                        &format!("/{API}/chapter?id={id}"),
                        c.str_or_null("title"),
                        c.float_or("order", 0.0),
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?;
        chapters.reverse();
        Ok(Manga {
            tags: self.parse_tags(json.arr("genres"), to_title_case),
            description: json.str_or_null("description"),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, json: &Value) -> Result<Vec<MangaPage>> {
        json.arr("pages")
            .ok_or_else(|| self.missing("pages"))?
            .iter()
            .map(|p| {
                let image = p
                    .str_or_null("imageUrl")
                    .ok_or_else(|| self.missing("imageUrl"))?;
                let page = self.base.page(image.clone());
                Ok(match p.str_or_null("drm") {
                    // The id stays that of the plain address.
                    Some(order) => MangaPage {
                        url: format!("{image}#{GT}{order}"),
                        ..page
                    },
                    None => page,
                })
            })
            .collect()
    }

    fn id_of(&self, json: &Value) -> Result<i64> {
        json.str_or_null("id")
            .and_then(|id| id.parse().ok())
            .ok_or_else(|| self.missing("id"))
    }

    fn missing(&self, field: &str) -> Error {
        Error::parse(
            format!("{field} is missing"),
            format!("https://{}", self.domain()),
        )
    }
}

fn sort_key(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Alphabetical => "title",
        SortOrder::Popularity => "follows",
        SortOrder::PopularityToday | SortOrder::PopularityWeek | SortOrder::PopularityMonth => "views",
        SortOrder::Rating => "likes",
        _ => "updated_at",
    }
}

const TILES: [&str; 9] = ["00", "01", "02", "10", "11", "12", "20", "21", "22"];

/// The decoded order: size of the shuffled area, tiles (row and column digits) that differ
/// from an even 3x3 split, and where each tile was moved to.
#[derive(Debug, Default, PartialEq)]
struct TileOrder {
    width: u32,
    height: u32,
    tiles: HashMap<String, Rect>,
    /// New place -> the tile that belongs there.
    moved: HashMap<String, String>,
}

impl TileOrder {
    fn parse(text: &str) -> Option<Self> {
        let mut order = Self::default();
        for part in text.split('|') {
            if let Some(width) = part.strip_prefix("sw:") {
                order.width = width.parse().ok()?;
            } else if let Some(height) = part.strip_prefix("sh:") {
                order.height = height.parse().ok()?;
            } else if let Some(((tile, rect), place)) = part
                .split_once('>')
                .and_then(|(left, place)| Some((left.split_once('@')?, place)))
            {
                let n: Vec<u32> = rect.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
                let [x, y, width, height] = n[..] else { return None };
                order.tiles.insert(tile.into(), Rect::new(x, y, width, height));
                order.moved.insert(place.into(), tile.into());
            }
        }
        Some(order)
    }

    fn tile(&self, key: &str) -> Option<Rect> {
        if let Some(rect) = self.tiles.get(key) {
            return Some(*rect);
        }
        let index = TILES.iter().position(|t| *t == key)? as u32;
        let (row, column) = (index / 3, index % 3);
        let (width, height) = (self.width / 3, self.height / 3);
        // The last row and column take the rest of the division.
        let rest = |i: u32, size: u32| if i == 2 { size % 3 } else { 0 };
        Some(Rect::new(
            column * width,
            row * height,
            width + rest(column, self.width),
            height + rest(row, self.height),
        ))
    }

    fn restore(&self, image: &Bitmap) -> Bitmap {
        let (full_width, full_height) = (image.width(), image.height());
        let mut out = Bitmap::new(full_width, full_height);
        // Whatever lies outside the shuffled area stays where it is.
        out.draw(image, Rect::new(0, 0, full_width, full_height), 0, 0);
        for place in TILES {
            let source = self.tile(place);
            let target = self.moved.get(place).and_then(|tile| self.tile(tile));
            if let (Some(source), Some(target)) = (source, target) {
                out.draw_scaled(image, source, target);
            }
        }
        out
    }
}

/// `decodeGt`: hex text XORed with a number as text; its last two digits choose the number.
fn decode_order(hex: &str) -> Option<String> {
    let (data, strategy) = hex.split_at_checked(hex.len().checked_sub(2)?)?;
    let key = (std::f64::consts::PI * key_factor(strategy.parse().ok()?)).to_string();
    let bytes = crypto::decode_hex(data).ok()?;
    let plain = bytes.iter().zip(key.bytes().cycle()).map(|(b, k)| b ^ k);
    String::from_utf8(plain.collect()).ok()
}

fn key_factor(strategy: usize) -> f64 {
    const FACTORS: [f64; 46] = [
        1.23872913102938,
        1.28767913123448,
        1.391378192300391,
        2.391378192500391,
        3.391378191230391,
        4.391373210965091,
        2.847291847392847,
        5.192847362847291,
        3.947382917483921,
        1.847392847291847,
        6.293847291847382,
        4.847291847392847,
        2.394827394827394,
        7.847291847392847,
        3.827394827394827,
        1.947382947382947,
        8.293847291847382,
        5.847291847392847,
        2.738472938472938,
        9.847291847392847,
        4.293847291847382,
        6.847291847392847,
        3.492847291847392,
        1.739482738472938,
        7.293847291847382,
        5.394827394827394,
        2.847391847392847,
        8.847291847392847,
        4.738472938472938,
        6.293847391847382,
        3.847291847392847,
        1.492847291847392,
        9.293847291847382,
        5.847291847392847,
        2.120381029475602,
        7.390481264726194,
        4.293012462419412,
        6.301412704170294,
        3.738472938472938,
        1.847291847392847,
        8.21390128014921,
        5.394827394827394,
        2.201381022038956,
        9.310129031284698,
        10.32131031284698,
        1.130712039820147,
    ];
    FACTORS.get(strategy).copied().unwrap_or(1.230982904034931)
}

#[async_trait]
impl MangaParser for MimiHentai {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::PopularityToday,
            SortOrder::PopularityWeek,
            SortOrder::PopularityMonth,
            SortOrder::Rating,
            SortOrder::Alphabetical,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            is_author_search_supported: true,
            is_tags_exclusion_supported: true,
            ..FilterCapabilities::default()
        }
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_json(&Self::list_url(page, order, filter)).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let json = self.base.get_json(&manga.url).await?;
        let gallery = format!("/{API}/gallery/{}", self.id_of(&json)?);
        let chapters = self.base.get_json(&gallery).await?;
        self.parse_details(manga, &json, &chapters)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_json(&chapter.url).await?)
    }

    fn redraw_image(&self, url: &str, bytes: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some((_, order)) = url.split_once('#').and_then(|(_, f)| f.split_once(GT)) else {
            return Ok(None);
        };
        let order = decode_order(order)
            .and_then(|text| TileOrder::parse(&text))
            .ok_or_else(|| Error::Image("unknown tile order".into()))?;
        if order.width == 0 || order.height == 0 {
            return Ok(None);
        }
        bitmap::redraw(bytes, |image| Ok(order.restore(image))).map(Some)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let json = self.base.get_json(&format!("/{API}/genres")).await?;
        Ok(FilterOptions {
            available_tags: self.parse_tags(json.as_array(), to_title_case),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use crate::util::bitmap::testing::{bands, value_at};

    #[test]
    fn lists_details_and_pages() {
        let p = MimiHentai::new(ctx());
        let filter = MangaListFilter {
            tags: [p.base.tag("5", "x")].into(),
            tags_exclude: [p.base.tag("6", "y")].into(),
            ..Default::default()
        };
        assert_eq!(
            MimiHentai::list_url(0, SortOrder::Rating, &filter),
            "/api/v2/manga/advance-search?page=0&max=18&genre=5&ex=6&sort=likes"
        );
        let plain = MangaListFilter::default();
        assert_eq!(
            MimiHentai::list_url(1, SortOrder::PopularityWeek, &plain),
            "/api/v2/manga/top-manga?page=1&timeType=1&limit=18"
        );
        assert_eq!(
            MimiHentai::list_url(1, SortOrder::Updated, &plain),
            "/api/v2/manga/tatcatruyen?page=1&sort=updated_at"
        );
        let entry = serde_json::json!({"id": 7, "title": "", "coverUrl": "https://c.test/a.jpg", "differentNames": ["B", ""],
            "authors": [{"name": "Ann"}], "genres": [{"id": 5, "name": "drama"}]});
        let list = p.parse_list(&serde_json::json!({"data": [entry]})).unwrap();
        assert_eq!(list, p.parse_list(&serde_json::json!([entry])).unwrap());
        assert_eq!(list[0].title, "Web chưa đặt tên");
        assert_eq!((list[0].id, list[0].alt_titles.len()), (p.base.uid_from_id(7), 1));
        let m = p
            .parse_details(
                &list[0],
                &serde_json::json!({"id": 7, "uploader": {"displayName": "Team"}, "genres": [{"id": 5, "name": "drama"}]}),
                &serde_json::json!([{"id": 9, "title": "Two", "order": 2, "createdAt": "2024-03-05T00:00:00.000000"}, {"id": 8, "order": 1, "createdAt": "x"}]),
            )
            .unwrap();
        assert_eq!(m.tags[0].title, "Drama");
        let c = m.chapters.unwrap();
        assert_eq!(c[1].url, "/api/v2/manga/chapter?id=9");
        assert_eq!((c[1].number, c[1].upload_date), (2.0, 1_709_596_800_000));
        assert_eq!(c[1].scanlator.as_deref(), Some("Team"));
        let pages = p
            .parse_pages(&serde_json::json!({"pages": [{"imageUrl": "https://c.test/1.jpg", "drm": "ab00"}, {"imageUrl": "https://c.test/2.jpg"}]}))
            .unwrap();
        assert_eq!(pages[0].url, "https://c.test/1.jpg#gt=ab00");
        assert_eq!(pages[0].id, p.base.uid("https://c.test/1.jpg"));
        assert_eq!(pages[1].url, "https://c.test/2.jpg");
    }

    /// Encodes like the site, to test the way back.
    fn encode(text: &str, strategy: usize) -> String {
        let key = (std::f64::consts::PI * key_factor(strategy)).to_string();
        let hex: String = text
            .bytes()
            .zip(key.bytes().cycle())
            .map(|(b, k)| format!("{:02x}", b ^ k))
            .collect();
        format!("{hex}{strategy:02}")
    }

    #[test]
    fn restores_shuffled_tiles() {
        let p = MimiHentai::new(ctx());
        // Rows of 16 pixels: the first and the last one are swapped, the rest below stays.
        let mut parts = vec!["sw:48".to_owned(), "sh:48".to_owned()];
        for (row, target) in [(0, 2), (1, 1), (2, 0)] {
            for column in 0..3 {
                parts.push(format!(
                    "{row}{column}@{},{},16,16>{target}{column}",
                    column * 16,
                    row * 16
                ));
            }
        }
        let shuffled = bands(48, &[(16, 200), (16, 100), (16, 50), (16, 150)]);
        for strategy in [0, 45, 77] {
            let url = format!("https://c.test/1.jpg#gt={}", encode(&parts.join("|"), strategy));
            let restored = p.redraw_image(&url, &shuffled).unwrap().unwrap();
            let image = Bitmap::decode(&restored).unwrap();
            let rows = [8, 24, 40, 56].map(|y| value_at(&image, 24, y));
            assert_eq!(rows, [50, 100, 200, 150]);
        }
        assert!(
            p.redraw_image("https://c.test/1.jpg", &shuffled)
                .unwrap()
                .is_none()
        );
        assert!(p.redraw_image("https://c.test/1.jpg#gt=zz00", &shuffled).is_err());
    }

    #[test]
    fn default_tiles_cover_the_area() {
        let order = TileOrder::parse("sw:50|sh:49").unwrap();
        assert_eq!(order.tile("00"), Some(Rect::new(0, 0, 16, 16)));
        assert_eq!(order.tile("22"), Some(Rect::new(32, 32, 18, 17)));
        assert_eq!(order.tile("33"), None);
    }
}
