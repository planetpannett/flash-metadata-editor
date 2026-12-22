//! Fuzzy, ranked search used by the language and MIME type pickers.
//!
//! Ranking (best first): exact name, exact code (incl. 2-letter / alternative
//! ISO codes), name starts with query, a word starts with query, name contains
//! query, code starts with query, typo-tolerant word match, letters in order.
//! Within the same quality, widely used languages come first, then shorter names.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Widely used languages, ranked first among equally good matches.
const POPULAR: &[&str] = &[
    "eng", "spa", "fre", "ger", "ita", "por", "jpn", "chi", "cmn", "yue", "kor", "rus", "ara", "hin",
    "dut", "swe", "nor", "nob", "nno", "dan", "fin", "pol", "tur", "gre", "heb", "tha", "vie", "ind",
    "may", "cze", "hun", "rum", "ukr", "bul", "hrv", "srp", "slo", "slv", "est", "lav", "lit", "per",
    "urd", "ben", "tam", "tel", "mar", "pan", "guj", "kan", "mal", "cat", "baq", "glg", "ice", "gle",
    "wel", "fil", "tgl", "afr", "swa", "bos", "mac", "alb", "arm", "geo", "aze", "kaz", "uzb", "mon",
    "khm", "lao", "bur", "nep", "sin", "amh", "som", "hau", "yor", "ibo", "zul", "xho", "lat", "epo",
    "und", "mul", "zxx", "mis",
];

/// Alternative ISO codes (two-letter and terminology codes) mapped to the codes in the list.
const ALIASES: &[(&str, &str)] = &[
    ("en", "eng"), ("es", "spa"), ("fr", "fre"), ("fra", "fre"), ("de", "ger"), ("deu", "ger"),
    ("it", "ita"), ("pt", "por"), ("ja", "jpn"), ("zh", "chi"), ("zho", "chi"), ("ko", "kor"),
    ("ru", "rus"), ("ar", "ara"), ("hi", "hin"), ("nl", "dut"), ("nld", "dut"), ("sv", "swe"),
    ("no", "nor"), ("nb", "nob"), ("nn", "nno"), ("da", "dan"), ("fi", "fin"), ("pl", "pol"),
    ("tr", "tur"), ("el", "gre"), ("ell", "gre"), ("he", "heb"), ("th", "tha"), ("vi", "vie"),
    ("id", "ind"), ("ms", "may"), ("msa", "may"), ("cs", "cze"), ("ces", "cze"), ("hu", "hun"),
    ("ro", "rum"), ("ron", "rum"), ("uk", "ukr"), ("bg", "bul"), ("hr", "hrv"), ("sr", "srp"),
    ("sk", "slo"), ("slk", "slo"), ("sl", "slv"), ("et", "est"), ("lv", "lav"), ("lt", "lit"),
    ("fa", "per"), ("fas", "per"), ("ur", "urd"), ("bn", "ben"), ("ta", "tam"), ("te", "tel"),
    ("mr", "mar"), ("pa", "pan"), ("gu", "guj"), ("kn", "kan"), ("ml", "mal"), ("ca", "cat"),
    ("eu", "baq"), ("eus", "baq"), ("gl", "glg"), ("is", "ice"), ("isl", "ice"), ("ga", "gle"),
    ("cy", "wel"), ("cym", "wel"), ("tl", "tgl"), ("af", "afr"), ("sw", "swa"), ("bs", "bos"),
    ("mk", "mac"), ("mkd", "mac"), ("sq", "alb"), ("sqi", "alb"), ("hy", "arm"), ("hye", "arm"),
    ("ka", "geo"), ("kat", "geo"), ("az", "aze"), ("kk", "kaz"), ("uz", "uzb"), ("mn", "mon"),
    ("km", "khm"), ("lo", "lao"), ("my", "bur"), ("mya", "bur"), ("ne", "nep"), ("si", "sin"),
    ("am", "amh"), ("so", "som"), ("ha", "hau"), ("yo", "yor"), ("ig", "ibo"), ("zu", "zul"),
    ("xh", "xho"), ("la", "lat"), ("eo", "epo"), ("bo", "tib"), ("bod", "tib"), ("mi", "mao"),
    ("mri", "mao"),
];

fn aliases() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| ALIASES.iter().copied().collect())
}

fn is_popular(code: &str) -> bool {
    POPULAR.contains(&code)
}

/// Lowercase, strip accents, turn punctuation into spaces, collapse spaces.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped: &str = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "a",
            'ç' | 'Ç' => "c",
            'è' | 'é' | 'ê' | 'ë' | 'ə' | 'ɛ' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ɨ' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
            'ñ' | 'Ñ' => "n",
            'ŋ' => "ng",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => "o",
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
            'ɓ' => "b",
            'ḥ' => "h",
            'ṣ' => "s",
            'ṭ' => "t",
            // combining marks: drop
            '\u{0300}'..='\u{036F}' => "",
            c if c.is_ascii_alphanumeric() => {
                out.push(c.to_ascii_lowercase());
                continue;
            }
            c if c.is_alphanumeric() => {
                for l in c.to_lowercase() {
                    out.push(l);
                }
                continue;
            }
            _ => " ",
        };
        out.push_str(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pre-folded list of names, built once per list.
pub struct Index {
    folded: Vec<String>,
}

impl Index {
    pub fn new<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        Self { folded: names.map(fold).collect() }
    }
}

/// Lower is better; None = no match.
fn score(name: &str, code: Option<&str>, q: &str) -> Option<u32> {
    if name == q {
        return Some(0);
    }
    if let Some(code) = code {
        let alias = aliases().get(q).copied();
        if code.eq_ignore_ascii_case(q) || alias == Some(code) {
            return Some(1);
        }
    }
    if name.starts_with(q) {
        return Some(2);
    }
    if name.split(' ').any(|w| w.starts_with(q)) {
        return Some(3);
    }
    if name.contains(q) {
        return Some(4);
    }
    if let Some(code) = code {
        if code.to_ascii_lowercase().starts_with(q) {
            return Some(5);
        }
    }
    if q.chars().count() >= 3 {
        let allowed = if q.chars().count() >= 6 { 2 } else { 1 };
        let best = name.split(' ').map(|w| typo_distance(w, q, allowed)).min().unwrap_or(usize::MAX);
        if best <= allowed {
            return Some(6 + best as u32);
        }
    }
    if is_subsequence(&q.replace(' ', ""), name) {
        return Some(9);
    }
    None
}

fn is_subsequence(q: &str, name: &str) -> bool {
    if q.chars().count() < 2 {
        return false;
    }
    let mut it = q.chars().peekable();
    for c in name.chars() {
        if it.peek() == Some(&c) {
            it.next();
        }
    }
    it.peek().is_none()
}

/// Distance between the query and the start of a word (as typed so far) or the whole word.
fn typo_distance(word: &str, q: &str, allowed: usize) -> usize {
    let w: Vec<char> = word.chars().collect();
    let qc: Vec<char> = q.chars().collect();
    let mut best = distance(&w, &qc, allowed);
    let ql = qc.len();
    for len in ql.saturating_sub(1)..=ql + 1 {
        if len > 0 && len < w.len() {
            best = best.min(distance(&w[..len], &qc, allowed));
        }
    }
    best
}

/// Damerau-Levenshtein (optimal string alignment) with early exit.
fn distance(a: &[char], b: &[char], max: usize) -> usize {
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        let mut row_min = usize::MAX;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return max + 1;
        }
    }
    d[n][m]
}

/// Indices into `names` that match `query`, best first. Empty query = everything in order.
pub fn rank(names: &[&str], codes: Option<&[&str]>, index: &Index, query: &str) -> Vec<usize> {
    let q = fold(query);
    if q.is_empty() {
        return (0..names.len()).collect();
    }
    let mut hits: Vec<(u32, usize, usize)> = Vec::new();
    for i in 0..names.len() {
        let code = codes.map(|c| c[i]);
        if let Some(s) = score(&index.folded[i], code, &q) {
            let pop = u32::from(!code.map(is_popular).unwrap_or(false));
            hits.push((s * 2 + pop, names[i].chars().count(), i));
        }
    }
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then_with(|| names[a.2].to_lowercase().cmp(&names[b.2].to_lowercase()))
    });
    hits.into_iter().map(|h| h.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::LANGUAGES;

    fn top(q: &str) -> String {
        let names: Vec<&str> = LANGUAGES.iter().map(|l| l.0).collect();
        let codes: Vec<&str> = LANGUAGES.iter().map(|l| l.1).collect();
        let idx = Index::new(names.iter().copied());
        let r = rank(&names, Some(&codes), &idx, q);
        names[r[0]].to_string()
    }

    #[test]
    fn ranking() {
        assert_eq!(top("eng"), "English");
        assert_eq!(top("englsh"), "English");
        assert_eq!(top("span"), "Spanish");
        assert_eq!(top("chin"), "Chinese");
        assert_eq!(top("germn"), "German");
        assert_eq!(top("deu"), "German");
        assert_eq!(top("de"), "German");
        assert_eq!(top("jap"), "Japanese");
        assert_eq!(top("fre"), "French");
        assert_eq!(top("mandarin"), "Mandarin Chinese");
        assert_eq!(top("und"), "Undetermined");
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Aasáx"), "aasax");
        assert_eq!(fold("  Hawai'i  Creole "), "hawai i creole");
    }
}
