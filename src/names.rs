//! Reads show, season, episode, episode title and year from file names such as
//! "The Expanse - S01E05 - Back to the Butcher.mkv", "the.expanse.s01e05.1080p.mkv",
//! "Show 1x05 Title.mp4" or "Movie Name (2015).mp4", and fills title patterns.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameParts {
    pub show: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: String,
    pub year: Option<u32>,
}

/// Release tags that end the useful part of a name.
const JUNK: &[&str] = &[
    "2160p", "1080p", "1080i", "720p", "576p", "480p", "4k", "uhd", "hdr", "hdr10", "dv", "web", "webrip", "web-dl", "webdl",
    "bluray", "blu-ray", "bdrip", "brrip", "remux", "hdtv", "dvdrip", "x264", "x265", "h264", "h265", "hevc", "avc", "aac",
    "ac3", "eac3", "ddp", "dd5", "dts", "truehd", "atmos", "10bit", "8bit", "proper", "repack", "amzn", "nf", "dsnp",
    "hmax", "atvp", "multi", "subs", "internal",
];

fn is_sep(c: char) -> bool {
    matches!(c, '.' | '_' | ' ' | '-' | '[' | ']' | '(' | ')')
}

/// "the.expanse_" -> "the expanse"
fn tidy(s: &str) -> String {
    let words: Vec<&str> = s.split(|c: char| matches!(c, '.' | '_' | ' ')).filter(|w| !w.is_empty()).collect();
    let mut out = words.join(" ");
    // strip separators and brackets left at either end
    out = out.trim_matches(|c: char| is_sep(c) || c.is_whitespace()).to_string();
    out
}

/// Cut a name at the first release tag ("Back to the Butcher 1080p WEB" -> "Back to the Butcher").
fn cut_junk(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut cut = s.len();
    let mut start = 0usize;
    for (i, c) in lower.char_indices().chain(std::iter::once((lower.len(), ' '))) {
        if is_sep(c) && c != '-' || i == lower.len() {
            let word = &lower[start..i];
            if JUNK.contains(&word) || (word.len() >= 3 && word.ends_with('p') && word[..word.len() - 1].parse::<u32>().is_ok()) {
                cut = cut.min(start);
                break;
            }
            start = i + c.len_utf8();
        }
    }
    s[..cut].to_string()
}

fn digits_at(b: &[u8], i: usize, max: usize) -> (Option<u32>, usize) {
    let mut j = i;
    while j < b.len() && j - i < max && b[j].is_ascii_digit() {
        j += 1;
    }
    if j == i {
        (None, i)
    } else {
        (std::str::from_utf8(&b[i..j]).ok().and_then(|s| s.parse().ok()), j)
    }
}

/// Find "S01E05" (or "s1e5", "S01 E05") or "1x05". Returns (start, end, season, episode).
fn find_episode(stem: &str) -> Option<(usize, usize, u32, u32)> {
    let b = stem.as_bytes();
    for i in 0..b.len() {
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        if !boundary {
            continue;
        }
        // S01E05
        if b[i] == b'S' || b[i] == b's' {
            let (s, j) = digits_at(b, i + 1, 3);
            if let Some(s) = s {
                let mut k = j;
                while k < b.len() && (b[k] == b' ' || b[k] == b'.') {
                    k += 1;
                }
                if k < b.len() && (b[k] == b'E' || b[k] == b'e') {
                    let (e, end) = digits_at(b, k + 1, 4);
                    if let Some(e) = e {
                        // multi-episode "S01E05E06" / "S01E05-E06": keep the first
                        let mut end = end;
                        while end + 1 < b.len() && (b[end] == b'E' || b[end] == b'e' || b[end] == b'-') {
                            let skip = if b[end] == b'-' && end + 1 < b.len() && (b[end + 1] == b'E' || b[end + 1] == b'e') { 2 } else { 1 };
                            let (more, e2) = digits_at(b, end + skip, 4);
                            if more.is_none() {
                                break;
                            }
                            end = e2;
                        }
                        return Some((i, end, s, e));
                    }
                }
            }
        }
        // 1x05
        if b[i].is_ascii_digit() {
            let (s, j) = digits_at(b, i, 2);
            if let Some(s) = s {
                if j < b.len() && (b[j] == b'x' || b[j] == b'X') {
                    let (e, end) = digits_at(b, j + 1, 3);
                    if let Some(e) = e {
                        if end - (j + 1) >= 2 && (end == b.len() || !b[end].is_ascii_alphanumeric()) {
                            return Some((i, end, s, e));
                        }
                    }
                }
            }
        }
    }
    None
}

/// A year like 2015 or (2015), from 1900 to 2099. Returns (start, end, year).
fn find_year(s: &str) -> Option<(usize, usize, u32)> {
    let b = s.as_bytes();
    let mut best = None;
    let mut i = 0;
    while i + 4 <= b.len() {
        let before_ok = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        let after_ok = i + 4 == b.len() || !b[i + 4].is_ascii_alphanumeric();
        if before_ok && after_ok && b[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            let y: u32 = s[i..i + 4].parse().unwrap_or(0);
            // a name can start with a year ("2001 A Space Odyssey"): prefer later ones
            if (1900..2100).contains(&y) && i > 0 {
                let (mut st, mut en) = (i, i + 4);
                if st > 0 && (b[st - 1] == b'(' || b[st - 1] == b'[') {
                    st -= 1;
                }
                if en < b.len() && (b[en] == b')' || b[en] == b']') {
                    en += 1;
                }
                best = Some((st, en, y));
            }
        }
        i += 1;
    }
    best
}

pub fn parse(stem: &str) -> NameParts {
    let mut p = NameParts::default();
    if let Some((st, en, s, e)) = find_episode(stem) {
        p.season = Some(s);
        p.episode = Some(e);
        let mut show = stem[..st].to_string();
        if let Some((ys, ye, y)) = find_year(&show) {
            p.year = Some(y);
            show = format!("{}{}", &show[..ys], &show[ye..]);
        }
        p.show = tidy(&show);
        p.episode_title = tidy(&cut_junk(&stem[en..]));
    } else {
        let mut name = cut_junk(stem);
        if let Some((ys, _, y)) = find_year(&name) {
            p.year = Some(y);
            name = name[..ys].to_string();
        }
        p.show = tidy(&name);
    }
    p
}

/// Two-digit numbers: 5 -> "05", 12 -> "12", 105 -> "105"
pub fn two(n: Option<u32>) -> String {
    n.map(|v| format!("{v:02}")).unwrap_or_default()
}

/// Fill {show} {season} {episode} {episode_title} {year} {file_name} (and {num}, done by the caller).
pub fn fill(pattern: &str, parts: &NameParts, file_stem: &str) -> String {
    pattern
        .replace("{show}", &parts.show)
        .replace("{season}", &two(parts.season))
        .replace("{episode}", &two(parts.episode))
        .replace("{episode_title}", &parts.episode_title)
        .replace("{year}", &parts.year.map(|y| y.to_string()).unwrap_or_default())
        .replace("{file_name}", file_stem)
}

pub const TOKENS: &[&str] = &["{show}", "{season}", "{episode}", "{episode_title}", "{year}", "{file_name}", "{num}"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes() {
        let p = parse("The Expanse - S01E05 - Back to the Butcher");
        assert_eq!(p.show, "The Expanse");
        assert_eq!((p.season, p.episode), (Some(1), Some(5)));
        assert_eq!(p.episode_title, "Back to the Butcher");

        let p = parse("the.expanse.s01e05.1080p.web.h264");
        assert_eq!(p.show, "the expanse");
        assert_eq!(p.episode_title, "");
        assert_eq!(p.episode, Some(5));

        let p = parse("Doctor Who (2005) - S10E01 - The Pilot [1080p]");
        assert_eq!(p.show, "Doctor Who");
        assert_eq!(p.year, Some(2005));
        assert_eq!(p.episode_title, "The Pilot");

        let p = parse("Show 1x05 Title");
        assert_eq!((p.show.as_str(), p.season, p.episode, p.episode_title.as_str()), ("Show", Some(1), Some(5), "Title"));

        let p = parse("Show - S02E03E04 - Double");
        assert_eq!((p.season, p.episode, p.episode_title.as_str()), (Some(2), Some(3), "Double"));
    }

    #[test]
    fn movies() {
        let p = parse("Blade Runner 2049 (2017)");
        assert_eq!(p.show, "Blade Runner 2049");
        assert_eq!(p.year, Some(2017));
        let p = parse("2001 A Space Odyssey 1968 1080p BluRay");
        assert_eq!(p.show, "2001 A Space Odyssey");
        assert_eq!(p.year, Some(1968));
        let p = parse("Home Video");
        assert_eq!((p.show.as_str(), p.year, p.season), ("Home Video", None, None));
    }

    #[test]
    fn filling() {
        let p = parse("The Expanse - S01E05 - Back to the Butcher");
        assert_eq!(
            fill("{show} - S{season}E{episode} - {episode_title}", &p, "x"),
            "The Expanse - S01E05 - Back to the Butcher"
        );
        assert_eq!(fill("{file_name}", &p, "stem"), "stem");
    }
}
