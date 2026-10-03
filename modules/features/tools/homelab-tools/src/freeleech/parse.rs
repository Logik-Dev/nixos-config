use quick_xml::Reader;
use quick_xml::escape::unescape;
use quick_xml::events::Event;
use std::collections::HashMap;

/// Un item du flux Torznab, tel que consommé par le farmer.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub title: String,
    pub link: Option<String>,
    pub size: i64,
    pub seeders: i64,
    pub leechers: i64,
    pub published: Option<i64>,
    pub hash: String,
    pub cats: Vec<String>,
    pub freeleech: bool,
}

enum Field {
    Title,
    Size,
    PubDate,
}

#[derive(Default)]
struct ItemBuilder {
    title: Option<String>,
    size_el: Option<String>,
    pubdate_el: Option<String>,
    enclosure_url: Option<String>,
    enclosure_len: Option<String>,
    attrs: HashMap<String, String>,
    cats: Vec<String>,
}

impl ItemBuilder {
    fn finish(self) -> Item {
        let seeders = parse_int(self.attrs.get("seeders").map(String::as_str)).unwrap_or(0);
        Item {
            title: self.title.unwrap_or_default(),
            link: self.enclosure_url,
            size: size_of(
                &self.attrs,
                self.size_el.as_deref(),
                self.enclosure_len.as_deref(),
            ),
            seeders,
            leechers: leechers_of(&self.attrs, seeders),
            published: parse_pubdate(self.pubdate_el.as_deref().unwrap_or("")),
            hash: self
                .attrs
                .get("infohash")
                .map(|h| h.to_lowercase())
                .unwrap_or_default(),
            cats: self.cats,
            freeleech: self.attrs.get("downloadvolumefactor").map(|v| v == "0") == Some(true),
        }
    }
}

fn parse_int(raw: Option<&str>) -> Option<i64> {
    raw?.trim().parse::<i64>().ok()
}

fn local_name(name: &str) -> &str {
    match name.rsplit_once(':') {
        Some((_, local)) => local,
        None => name,
    }
}

pub fn parse_items(xml: &str) -> Result<Vec<Item>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let mut items = Vec::new();
    let mut cur: Option<ItemBuilder> = None;
    let mut field: Option<Field> = None;
    let mut depth: i64 = 0;

    loop {
        match reader.read_event() {
            Err(e) => return Err(format!("XML invalide : {e}")),
            Ok(Event::Eof) => {
                if depth != 0 {
                    return Err("XML invalide : balise non fermée".into());
                }
                break;
            }
            Ok(Event::Start(e)) => {
                depth += 1;
                if cur.is_none() && local_name(e.name().as_ref()) == "item" {
                    cur = Some(ItemBuilder::default());
                    continue;
                }
                let Some(builder) = cur.as_mut() else {
                    continue;
                };
                match local_name(e.name().as_ref()) {
                    "enclosure" => apply_enclosure(builder, &e),
                    "attr" => apply_attr(builder, &e),
                    "title" => field = Some(Field::Title),
                    "size" => field = Some(Field::Size),
                    "pubDate" => field = Some(Field::PubDate),
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let Some(builder) = cur.as_mut() else {
                    continue;
                };
                match local_name(e.name().as_ref()) {
                    "enclosure" => apply_enclosure(builder, &e),
                    "attr" => apply_attr(builder, &e),
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                if let (Some(builder), Some(field)) = (cur.as_mut(), field.as_ref()) {
                    let raw = t.xml10_content();
                    let text = unescape(&raw)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| raw.into_owned());
                    let slot = match field {
                        Field::Title => &mut builder.title,
                        Field::Size => &mut builder.size_el,
                        Field::PubDate => &mut builder.pubdate_el,
                    };
                    slot.get_or_insert_with(String::new).push_str(&text);
                }
            }
            Ok(Event::End(e)) => {
                depth -= 1;
                match local_name(e.name().as_ref()) {
                    "item" => {
                        if let Some(builder) = cur.take() {
                            items.push(builder.finish());
                        }
                        field = None;
                    }
                    "title" | "size" | "pubDate" => field = None,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Ok(items)
}

fn apply_enclosure(builder: &mut ItemBuilder, e: &quick_xml::events::BytesStart) {
    for attr in e.attributes().flatten() {
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Explicit1_0)
            .map(|v| v.into_owned())
            .unwrap_or_default();
        match attr.key.as_ref() {
            "url" => builder.enclosure_url = Some(value),
            "length" => builder.enclosure_len = Some(value),
            _ => {}
        }
    }
}

fn apply_attr(builder: &mut ItemBuilder, e: &quick_xml::events::BytesStart) {
    let mut name = None;
    let mut value = None;
    for attr in e.attributes().flatten() {
        let v = attr
            .normalized_value(quick_xml::XmlVersion::Explicit1_0)
            .map(|v| v.into_owned())
            .unwrap_or_default();
        match attr.key.as_ref() {
            "name" => name = Some(v),
            "value" => value = Some(v),
            _ => {}
        }
    }
    let (Some(name), Some(value)) = (name, value) else {
        return;
    };
    if name == "category" {
        builder.cats.push(value);
    } else {
        builder.attrs.insert(name, value);
    }
}

pub fn size_of(
    attrs: &HashMap<String, String>,
    size_el: Option<&str>,
    enclosure_len: Option<&str>,
) -> i64 {
    for candidate in [
        attrs.get("size").map(String::as_str),
        size_el,
        enclosure_len,
    ] {
        if let Some(value) = candidate.and_then(|raw| raw.trim().parse::<i64>().ok())
            && value > 0
        {
            return value;
        }
    }
    0
}

pub fn leechers_of(attrs: &HashMap<String, String>, seeders: i64) -> i64 {
    if let Some(raw) = attrs.get("leechers") {
        return raw
            .trim()
            .parse::<i64>()
            .ok()
            .map(|n| n.max(0))
            .unwrap_or(0);
    }
    if let Some(raw) = attrs.get("peers") {
        return raw
            .trim()
            .parse::<i64>()
            .ok()
            .map(|n| (n - seeders).max(0))
            .unwrap_or(0);
    }
    0
}

pub fn parse_pubdate(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let rest = match raw.split_once(',') {
        Some((head, tail)) if head.chars().all(|c| c.is_ascii_alphabetic()) => tail.trim(),
        _ => raw,
    };
    let mut tokens = rest.split_whitespace();
    let day: u32 = tokens.next()?.parse().ok()?;
    let month = month_number(tokens.next()?)?;
    let year: i64 = tokens.next()?.parse().ok()?;
    let (hour, minute, second) = parse_time(tokens.next()?)?;
    let offset = parse_offset(tokens.next()?)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64 - offset)
}

fn month_number(name: &str) -> Option<u32> {
    match name.get(..3)?.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_time(raw: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = raw.split(':').collect();
    match parts.as_slice() {
        [h, m] => Some((h.parse().ok()?, m.parse().ok()?, 0)),
        [h, m, s] => Some((h.parse().ok()?, m.parse().ok()?, s.parse().ok()?)),
        _ => None,
    }
}

fn parse_offset(raw: &str) -> Option<i64> {
    let bytes = raw.as_bytes();
    if bytes.len() == 5 && (bytes[0] == b'+' || bytes[0] == b'-') {
        let hours: i64 = raw[1..3].parse().ok()?;
        let minutes: i64 = raw[3..5].parse().ok()?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        let sign = if bytes[0] == b'-' { -1 } else { 1 };
        return Some(sign * (hours * 3600 + minutes * 60));
    }
    match raw.to_ascii_uppercase().as_str() {
        "GMT" | "UT" | "UTC" | "Z" => Some(0),
        "EST" => Some(-5 * 3600),
        "EDT" => Some(-4 * 3600),
        "CST" => Some(-6 * 3600),
        "CDT" => Some(-5 * 3600),
        "MST" => Some(-7 * 3600),
        "MDT" => Some(-6 * 3600),
        "PST" => Some(-8 * 3600),
        "PDT" => Some(-7 * 3600),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Flux</title>
    <item>
      <title>Some.Release.2026.1080p</title>
      <size>1073741824</size>
      <pubDate>Wed, 01 Oct 2026 12:00:00 +0000</pubDate>
      <enclosure url="http://indexer/dl/1&amp;x=1" length="1073741824" type="application/x-bittorrent"/>
      <torznab:attr name="category" value="2000"/>
      <torznab:attr name="category" value="2040"/>
      <torznab:attr name="seeders" value="22"/>
      <torznab:attr name="peers" value="44"/>
      <torznab:attr name="infohash" value="ABCDEF0123456789ABCDEF0123456789ABCDEF01"/>
      <torznab:attr name="downloadvolumefactor" value="0"/>
    </item>
    <item>
      <title>Pain</title>
      <torznab:attr name="seeders" value="3"/>
      <torznab:attr name="infohash" value="BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"/>
      <torznab:attr name="downloadvolumefactor" value="1"/>
    </item>
  </channel>
</rss>"#;

    #[test]
    fn parse_items_extracts_every_field() {
        let items = parse_items(FEED).unwrap();
        assert_eq!(items.len(), 2);

        let it = &items[0];
        assert_eq!(it.title, "Some.Release.2026.1080p");
        assert_eq!(it.link.as_deref(), Some("http://indexer/dl/1&x=1"));
        assert_eq!(it.size, 1073741824);
        assert_eq!(it.seeders, 22);
        assert_eq!(it.leechers, 22);
        assert_eq!(it.published, Some(1790856000));
        assert_eq!(it.hash, "abcdef0123456789abcdef0123456789abcdef01");
        assert_eq!(it.cats, vec!["2000", "2040"]);
        assert!(it.freeleech);

        let it = &items[1];
        assert_eq!(it.link, None);
        assert_eq!(it.size, 0);
        assert_eq!(it.seeders, 3);
        assert_eq!(it.leechers, 0);
        assert_eq!(it.published, None);
        assert!(!it.freeleech);
        assert!(it.cats.is_empty());
    }

    #[test]
    fn parse_items_rejects_malformed_xml() {
        assert!(parse_items("<rss><item>").is_err());
    }

    #[test]
    fn size_prefers_attr_then_size_element_then_enclosure() {
        assert_eq!(size_of(&attrs(&[("size", "42")]), Some("7"), Some("9")), 42);
        assert_eq!(size_of(&attrs(&[]), Some("7"), Some("9")), 7);
        assert_eq!(size_of(&attrs(&[]), None, Some("9")), 9);
    }

    #[test]
    fn size_skips_zero_and_unparsable_candidates() {
        assert_eq!(size_of(&attrs(&[("size", "0")]), Some("7"), Some("9")), 7);
        assert_eq!(size_of(&attrs(&[("size", "x")]), None, Some("9")), 9);
        assert_eq!(size_of(&attrs(&[]), Some("0"), Some("0")), 0);
        assert_eq!(size_of(&attrs(&[]), None, None), 0);
    }

    #[test]
    fn leechers_prefers_explicit_attr() {
        assert_eq!(
            leechers_of(&attrs(&[("leechers", "5"), ("peers", "99")]), 10),
            5
        );
    }

    #[test]
    fn leechers_derives_from_peers_minus_seeders_and_clamps() {
        assert_eq!(leechers_of(&attrs(&[("peers", "44")]), 22), 22);
        assert_eq!(leechers_of(&attrs(&[("peers", "9")]), 9), 0);
        assert_eq!(leechers_of(&attrs(&[("peers", "1")]), 9), 0);
        assert_eq!(leechers_of(&attrs(&[]), 9), 0);
    }

    #[test]
    fn pubdate_parses_rfc2822_variants() {
        assert_eq!(
            parse_pubdate("Wed, 01 Oct 2026 12:00:00 +0000"),
            Some(1790856000)
        );
        assert_eq!(
            parse_pubdate("Wed, 1 Oct 2026 12:00:00 GMT"),
            Some(1790856000)
        );
        assert_eq!(
            parse_pubdate("01 Oct 2026 12:00:00 +0200"),
            Some(1790848800)
        );
        assert_eq!(
            parse_pubdate("01 Oct 2026 12:00:00 -0430"),
            Some(1790872200)
        );
    }

    #[test]
    fn pubdate_rejects_useless_values() {
        assert_eq!(parse_pubdate(""), None);
        assert_eq!(parse_pubdate("pas une date"), None);
        assert_eq!(parse_pubdate("Wed, 32 Oct 2026 12:00:00 +0000"), None);
        assert_eq!(parse_pubdate("Wed, 31 Feb 2026 12:00:00 +0000"), None);
        assert_eq!(parse_pubdate("Wed, 01 Oct 2026 25:00:00 +0000"), None);
    }
}
