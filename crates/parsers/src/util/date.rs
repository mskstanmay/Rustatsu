//! Port of the parts of `java.text.SimpleDateFormat` that sources use for parsing.
//!
//! Behaviour follows the JDK so ported parsers produce the same timestamps:
//! - fields skip leading spaces/tabs; literals must match exactly;
//! - `MMM`+ matches full then short month names (case-insensitive, longest match);
//! - missing fields default to 1970-01-01 00:00:00 (so `"d MMMM"` yields year 1970);
//! - lenient overflow (day 32 rolls into the next month);
//! - `yy` resolves two-digit years into the window starting 80 years ago;
//! - text after the pattern is ignored.
//!
//! Times are interpreted as UTC (the oracle runs the JVM with `-Duser.timezone=UTC`).
//! Month names come from a JVM-generated table (Java 21 CLDR) in [`MONTHS`].

use chrono::{Datelike, Duration, Months, NaiveDate, Utc};

/// `(locale, full month names, short month names)`, generated with
/// `DateFormatSymbols.getInstance(locale)` on Java 21. `""` is `Locale.ROOT`.
const MONTHS: &[(&str, [&str; 12], [&str; 12])] = &[
    (
        "",
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
    ),
    (
        "en",
        [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
    ),
    (
        "pt",
        [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ],
        [
            "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.", "dez.",
        ],
    ),
    (
        "tr",
        [
            "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
            "Kasım", "Aralık",
        ],
        [
            "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara",
        ],
    ),
    (
        "es",
        [
            "enero",
            "febrero",
            "marzo",
            "abril",
            "mayo",
            "junio",
            "julio",
            "agosto",
            "septiembre",
            "octubre",
            "noviembre",
            "diciembre",
        ],
        [
            "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
        ],
    ),
    (
        "ar",
        [
            "يناير",
            "فبراير",
            "مارس",
            "أبريل",
            "مايو",
            "يونيو",
            "يوليو",
            "أغسطس",
            "سبتمبر",
            "أكتوبر",
            "نوفمبر",
            "ديسمبر",
        ],
        [
            "يناير",
            "فبراير",
            "مارس",
            "أبريل",
            "مايو",
            "يونيو",
            "يوليو",
            "أغسطس",
            "سبتمبر",
            "أكتوبر",
            "نوفمبر",
            "ديسمبر",
        ],
    ),
    (
        "fr",
        [
            "janvier",
            "février",
            "mars",
            "avril",
            "mai",
            "juin",
            "juillet",
            "août",
            "septembre",
            "octobre",
            "novembre",
            "décembre",
        ],
        [
            "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc.",
        ],
    ),
    (
        "vi",
        [
            "tháng 1",
            "tháng 2",
            "tháng 3",
            "tháng 4",
            "tháng 5",
            "tháng 6",
            "tháng 7",
            "tháng 8",
            "tháng 9",
            "tháng 10",
            "tháng 11",
            "tháng 12",
        ],
        [
            "thg 1", "thg 2", "thg 3", "thg 4", "thg 5", "thg 6", "thg 7", "thg 8", "thg 9", "thg 10",
            "thg 11", "thg 12",
        ],
    ),
    (
        "th",
        [
            "มกราคม",
            "กุมภาพันธ์",
            "มีนาคม",
            "เมษายน",
            "พฤษภาคม",
            "มิถุนายน",
            "กรกฎาคม",
            "สิงหาคม",
            "กันยายน",
            "ตุลาคม",
            "พฤศจิกายน",
            "ธันวาคม",
        ],
        [
            "ม.ค.",
            "ก.พ.",
            "มี.ค.",
            "เม.ย.",
            "พ.ค.",
            "มิ.ย.",
            "ก.ค.",
            "ส.ค.",
            "ก.ย.",
            "ต.ค.",
            "พ.ย.",
            "ธ.ค.",
        ],
    ),
    (
        "id",
        [
            "Januari",
            "Februari",
            "Maret",
            "April",
            "Mei",
            "Juni",
            "Juli",
            "Agustus",
            "September",
            "Oktober",
            "November",
            "Desember",
        ],
        [
            "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
        ],
    ),
    (
        "ru",
        [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ],
        [
            "янв.",
            "февр.",
            "мар.",
            "апр.",
            "мая",
            "июн.",
            "июл.",
            "авг.",
            "сент.",
            "окт.",
            "нояб.",
            "дек.",
        ],
    ),
    (
        "ja",
        [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
        [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
    ),
    (
        "zh",
        [
            "一月",
            "二月",
            "三月",
            "四月",
            "五月",
            "六月",
            "七月",
            "八月",
            "九月",
            "十月",
            "十一月",
            "十二月",
        ],
        [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
    ),
    (
        "pl",
        [
            "stycznia",
            "lutego",
            "marca",
            "kwietnia",
            "maja",
            "czerwca",
            "lipca",
            "sierpnia",
            "września",
            "października",
            "listopada",
            "grudnia",
        ],
        [
            "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
        ],
    ),
    (
        "ko",
        [
            "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
        ],
        [
            "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
        ],
    ),
    (
        "it",
        [
            "gennaio",
            "febbraio",
            "marzo",
            "aprile",
            "maggio",
            "giugno",
            "luglio",
            "agosto",
            "settembre",
            "ottobre",
            "novembre",
            "dicembre",
        ],
        [
            "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
        ],
    ),
    (
        "de",
        [
            "Januar",
            "Februar",
            "März",
            "April",
            "Mai",
            "Juni",
            "Juli",
            "August",
            "September",
            "Oktober",
            "November",
            "Dezember",
        ],
        [
            "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez.",
        ],
    ),
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Field(char, usize),
    Literal(char),
}

/// A compiled `SimpleDateFormat` pattern for one locale.
#[derive(Debug, Clone)]
pub struct DateFormat {
    tokens: Vec<Token>,
    months: [&'static str; 12],
    short_months: [&'static str; 12],
}

impl DateFormat {
    /// `locale` is a language tag; unknown languages fall back to English names.
    pub fn new(pattern: &str, locale: &str) -> Self {
        let lang = locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        let (_, months, short_months) = MONTHS
            .iter()
            .find(|(l, ..)| *l == lang)
            .or_else(|| MONTHS.iter().find(|(l, ..)| *l == "en"))
            .expect("English month table");
        Self {
            tokens: compile(pattern),
            months: *months,
            short_months: *short_months,
        }
    }

    /// Epoch millis, or `None` if the text does not match (Java `parse` → null).
    pub fn parse(&self, text: &str) -> Option<i64> {
        let chars: Vec<char> = text.chars().collect();
        let mut pos = 0usize;
        let mut f = Fields::default();
        for (i, token) in self.tokens.iter().enumerate() {
            match *token {
                Token::Literal(c) => {
                    if chars.get(pos) != Some(&c) {
                        return None;
                    }
                    pos += 1;
                }
                Token::Field(letter, count) => {
                    while matches!(chars.get(pos), Some(' ' | '\t')) {
                        pos += 1;
                    }
                    if pos >= chars.len() {
                        return None;
                    }
                    if matches!(letter, 'M' | 'L') && count >= 3 {
                        let (month, len) = self.match_month(&chars[pos..])?;
                        f.month = Some(month as i64);
                        pos += len;
                        continue;
                    }
                    // Abutting numeric fields ("yyyyMMdd") take exactly `count` digits.
                    let abutting =
                        matches!(self.tokens.get(i + 1), Some(Token::Field(c, _)) if c.is_ascii_alphabetic());
                    let start = pos;
                    while pos < chars.len()
                        && chars[pos].is_ascii_digit()
                        && (!abutting || pos - start < count)
                    {
                        pos += 1;
                    }
                    if pos == start {
                        return None;
                    }
                    let digits: String = chars[start..pos].iter().collect();
                    let value: i64 = digits.parse().ok()?;
                    match letter {
                        'y' | 'Y' | 'u' => {
                            f.year = Some(if count <= 2 && digits.len() == 2 {
                                resolve_two_digit_year(value)
                            } else {
                                value
                            })
                        }
                        'M' | 'L' => f.month = Some(value - 1),
                        'd' => f.day = Some(value),
                        'D' => f.day_of_year = Some(value),
                        'H' | 'k' => f.hour = Some(if letter == 'k' && value == 24 { 0 } else { value }),
                        'h' | 'K' => f.hour = Some(value % 12),
                        'm' => f.minute = Some(value),
                        's' => f.second = Some(value),
                        'S' => f.millis = Some(value),
                        _ => {} // other numeric fields are parsed but not used
                    }
                }
            }
        }
        f.to_millis()
    }

    /// Port of `DateFormat.parseSafe`: 0 when the text is missing or unparseable.
    pub fn parse_safe(&self, text: Option<&str>) -> i64 {
        text.filter(|t| !t.is_empty())
            .and_then(|t| self.parse(t))
            .unwrap_or(0)
    }

    /// Longest case-insensitive match among full names, then short names.
    fn match_month(&self, text: &[char]) -> Option<(usize, usize)> {
        [&self.months, &self.short_months].into_iter().find_map(|names| {
            names
                .iter()
                .enumerate()
                .filter_map(|(i, name)| {
                    let n: Vec<char> = name.chars().collect();
                    let candidate = text.get(..n.len())?;
                    let equal = candidate
                        .iter()
                        .zip(&n)
                        .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
                    equal.then_some((i, n.len()))
                })
                .max_by_key(|(_, len)| *len)
        })
    }
}

#[derive(Default)]
struct Fields {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    day_of_year: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    millis: Option<i64>,
}

impl Fields {
    /// Lenient `GregorianCalendar` resolution with 1970-01-01 defaults.
    fn to_millis(&self) -> Option<i64> {
        let year = i32::try_from(self.year.unwrap_or(1970)).ok()?;
        let base = NaiveDate::from_ymd_opt(year, 1, 1)?;
        let date = if let (Some(doy), None) = (self.day_of_year, self.day) {
            base.checked_add_signed(Duration::days(doy - 1))?
        } else {
            let month = self.month.unwrap_or(0);
            let first = if month >= 0 {
                base.checked_add_months(Months::new(u32::try_from(month).ok()?))?
            } else {
                base.checked_sub_months(Months::new(u32::try_from(-month).ok()?))?
            };
            first.checked_add_signed(Duration::days(self.day.unwrap_or(1) - 1))?
        };
        // `GregorianCalendar` uses the Julian calendar before 1582-10-15. That matters
        // for bogus years (e.g. "26" parsed with `yyyy` is year 26 AD, a real upstream
        // quirk on some sites), where the two calendars differ by days.
        let day_millis = if date < NaiveDate::from_ymd_opt(1582, 10, 15)? {
            let month0 = self.month.unwrap_or(0);
            let y = i64::from(year) + month0.div_euclid(12);
            let m = month0.rem_euclid(12) + 1;
            let first = julian_day_number(y, m, 1);
            let jdn = match (self.day_of_year, self.day) {
                (Some(doy), None) => julian_day_number(i64::from(year), 1, 1) + doy - 1,
                _ => first + self.day.unwrap_or(1) - 1,
            };
            (jdn - UNIX_EPOCH_JDN) * 86_400_000
        } else {
            date.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis()
        };
        let time = Duration::hours(self.hour.unwrap_or(0))
            + Duration::minutes(self.minute.unwrap_or(0))
            + Duration::seconds(self.second.unwrap_or(0))
            + Duration::milliseconds(self.millis.unwrap_or(0));
        Some(day_millis + time.num_milliseconds())
    }
}

/// Julian day number of 1970-01-01.
const UNIX_EPOCH_JDN: i64 = 2_440_588;

/// Julian-calendar date to Julian day number.
fn julian_day_number(year: i64, month: i64, day: i64) -> i64 {
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    day + (153 * m + 2) / 5 + 365 * y + y.div_euclid(4) - 32083
}

/// JDK `SimpleDateFormat` two-digit year window: 80 years before now, 20 after.
fn resolve_two_digit_year(value: i64) -> i64 {
    let start_year = i64::from(Utc::now().year()) - 80;
    let ambiguous = start_year % 100;
    value + (start_year / 100) * 100 + if value < ambiguous { 100 } else { 0 }
}

fn compile(pattern: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                tokens.push(Token::Literal('\''));
                i += 2;
                continue;
            }
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        tokens.push(Token::Literal('\''));
                        i += 2;
                        continue;
                    }
                    break;
                }
                tokens.push(Token::Literal(chars[i]));
                i += 1;
            }
            i += 1;
        } else if c.is_ascii_alphabetic() {
            let mut count = 1;
            while chars.get(i + count) == Some(&c) {
                count += 1;
            }
            tokens.push(Token::Field(c, count));
            i += count;
        } else {
            tokens.push(Token::Literal(c));
            i += 1;
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    #[test]
    fn common_madara_patterns() {
        assert_eq!(
            DateFormat::new("MMMM d, yyyy", "en").parse("March 5, 2024"),
            Some(ms(2024, 3, 5))
        );
        assert_eq!(
            DateFormat::new("MMMM dd, yyyy", "en").parse("january 15, 2023"),
            Some(ms(2023, 1, 15))
        );
        assert_eq!(
            DateFormat::new("dd/MM/yyyy", "tr").parse("07/11/2022"),
            Some(ms(2022, 11, 7))
        );
        assert_eq!(
            DateFormat::new("d 'de' MMMMM 'de' yyyy", "pt").parse("3 de março de 2021"),
            Some(ms(2021, 3, 3))
        );
        assert_eq!(
            DateFormat::new("d MMMM، yyyy", "ar").parse("12 مارس، 2023"),
            Some(ms(2023, 3, 12))
        );
        assert_eq!(
            DateFormat::new("MMM d, yyyy", "en").parse("Sep 9, 2020"),
            Some(ms(2020, 9, 9))
        );
        assert_eq!(
            DateFormat::new("dd MMM yyyy", "fr").parse("02 janv. 2024"),
            Some(ms(2024, 1, 2))
        );
        assert_eq!(
            DateFormat::new("yyyy-MM-dd", "en").parse("2020-02-30"),
            Some(ms(2020, 3, 1)),
            "lenient"
        );
    }

    #[test]
    fn jdk_quirks_are_preserved() {
        // Missing year defaults to 1970.
        assert_eq!(
            DateFormat::new("d MMMM", "en").parse("5 March"),
            Some(ms(1970, 3, 5))
        );
        // `mm` is minutes: the month stays January.
        assert_eq!(
            DateFormat::new("dd/mm/yyyy", "en").parse("05/03/2024"),
            Some(ms(2024, 1, 5) + 3 * 60_000)
        );
        // Locale.ROOT only knows short month names, so full names fail to parse.
        assert_eq!(DateFormat::new("MMMM d, yyyy", "").parse("March 5, 2024"), None);
        // Trailing text is ignored; garbage fails.
        assert_eq!(
            DateFormat::new("dd.MM.yyyy", "ru").parse("01.02.2023 12:00"),
            Some(ms(2023, 2, 1))
        );
        assert_eq!(DateFormat::new("dd.MM.yyyy", "ru").parse_safe(Some("вчера")), 0);
        assert_eq!(
            DateFormat::new("dd/MM/yy", "en").parse("01/02/23"),
            Some(ms(2023, 2, 1))
        );
    }

    #[test]
    fn julian_calendar_before_gregorian_cutover() {
        // Values from the JVM (UTC): Toonily's "MMMM dd, yyyy" with a 2-digit year.
        // java: new SimpleDateFormat("MMMM dd, yyyy", Locale.ENGLISH).parse(s).getTime() (UTC)
        let f = DateFormat::new("MMMM dd, yyyy", "en");
        assert_eq!(f.parse("January 01, 26"), Some(-61_346_851_200_000));
        assert_eq!(f.parse("March 3, 25"), Some(-61_373_116_800_000));
        assert_eq!(
            f.parse("February 29, 1500"),
            Some(-14_825_894_400_000),
            "Julian leap year"
        );
        assert_eq!(
            f.parse("October 04, 1582"),
            Some(-12_219_379_200_000),
            "last Julian day"
        );
        assert_eq!(
            f.parse("October 15, 1582"),
            Some(-12_219_292_800_000),
            "first Gregorian day"
        );
    }

    #[test]
    fn hours_and_cjk_literals() {
        assert_eq!(
            DateFormat::new("MMMM d, HH:mm", "en").parse("May 4, 13:30"),
            Some(ms(1970, 5, 4) + (13 * 60 + 30) * 60_000)
        );
        assert_eq!(
            DateFormat::new("YYYY 年 M 月 d 日", "zh").parse("2023 年 4 月 9 日"),
            Some(ms(2023, 4, 9))
        );
    }
}
