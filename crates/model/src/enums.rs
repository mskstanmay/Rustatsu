use serde::{Deserialize, Serialize};

/// Declares an enum mirroring a Kotlin enum class. Each variant carries the Kotlin
/// constant name, used for serde, `Display` and `FromStr`.
macro_rules! kotlin_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $kt:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $kt)] $variant),+ }

        impl $name {
            /// All variants in declaration order (Kotlin's `entries`).
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The Kotlin enum constant name, e.g. `"POPULARITY_ASC"`.
            pub const fn as_str(self) -> &'static str {
                match self { $($name::$variant => $kt),+ }
            }
        }

        impl std::str::FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|v| v.as_str().eq_ignore_ascii_case(s))
                    .ok_or_else(|| format!("unknown {}: {s}", stringify!($name)))
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

kotlin_enum!(
    /// Publication state of a title.
    MangaState {
        Ongoing = "ONGOING", Finished = "FINISHED", Abandoned = "ABANDONED",
        Paused = "PAUSED", Upcoming = "UPCOMING", Restricted = "RESTRICTED",
    }
);

kotlin_enum!(
    /// Content rating of a title.
    ContentRating { Safe = "SAFE", Suggestive = "SUGGESTIVE", Adult = "ADULT" }
);

kotlin_enum!(
    /// Kind of content a source or title provides.
    ContentType {
        Manga = "MANGA", Manhwa = "MANHWA", Manhua = "MANHUA", Hentai = "HENTAI",
        Comics = "COMICS", Novel = "NOVEL", OneShot = "ONE_SHOT", Doujinshi = "DOUJINSHI",
        ImageSet = "IMAGE_SET", ArtistCg = "ARTIST_CG", GameCg = "GAME_CG", Other = "OTHER",
    }
);

kotlin_enum!(
    /// Target demographic.
    Demographic {
        Shounen = "SHOUNEN", Shoujo = "SHOUJO", Seinen = "SEINEN",
        Josei = "JOSEI", Kodomo = "KODOMO", None = "NONE",
    }
);

kotlin_enum!(
    /// Sort orders a source may support. Declaration order matters: a parser's default
    /// sort order is the first entry of `ALL` that the parser supports.
    SortOrder {
        Updated = "UPDATED", UpdatedAsc = "UPDATED_ASC",
        Popularity = "POPULARITY", PopularityAsc = "POPULARITY_ASC",
        Rating = "RATING", RatingAsc = "RATING_ASC",
        Newest = "NEWEST", NewestAsc = "NEWEST_ASC",
        Alphabetical = "ALPHABETICAL", AlphabeticalDesc = "ALPHABETICAL_DESC",
        Added = "ADDED", AddedAsc = "ADDED_ASC",
        Relevance = "RELEVANCE",
        PopularityHour = "POPULARITY_HOUR", PopularityToday = "POPULARITY_TODAY",
        PopularityWeek = "POPULARITY_WEEK", PopularityMonth = "POPULARITY_MONTH",
        PopularityYear = "POPULARITY_YEAR",
    }
);

impl SortOrder {
    /// Port of `AbstractMangaParser.defaultSortOrder`: the first declared order that
    /// the parser supports.
    pub fn default_of(supported: &[SortOrder]) -> Option<SortOrder> {
        Self::ALL.iter().copied().find(|o| supported.contains(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_names_match_kotlin() {
        for v in SortOrder::ALL {
            assert_eq!(serde_json::to_string(v).unwrap(), format!("\"{v}\""));
        }
        assert_eq!(
            serde_json::to_string(&ContentType::ArtistCg).unwrap(),
            "\"ARTIST_CG\""
        );
        assert_eq!(
            "popularity_asc".parse::<SortOrder>().unwrap(),
            SortOrder::PopularityAsc
        );
    }

    #[test]
    fn default_sort_order_uses_declaration_order() {
        let supported = [SortOrder::Alphabetical, SortOrder::Popularity];
        assert_eq!(SortOrder::default_of(&supported), Some(SortOrder::Popularity));
    }
}
