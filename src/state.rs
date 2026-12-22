//! Presets (a saved set of changes) and the settings export file, as JSON.

use crate::backup::q;
use crate::json::{self, Value};
use crate::model::{
    AddAttachment, AttachmentInfo, AttachmentMatch, Attachments, Changes, Cover, CoverMode, DeleteAttachment, FileSource, Flag,
    General, KindChanges, MetaTags, NameCond, Numbered, ReplaceAttachment, Rule, SourceMode, Track,
};

/// Language index <-> code, so presets keep working if the language list changes.
pub struct LangMap<'a> {
    pub codes: &'a [&'a str],
}

impl LangMap<'_> {
    fn code(&self, i: usize) -> String {
        self.codes.get(i).map(|c| c.to_string()).unwrap_or_else(|| "und".into())
    }
    fn index(&self, c: &str) -> usize {
        self.codes.iter().position(|x| *x == c).or_else(|| self.codes.iter().position(|x| *x == "und")).unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
pub struct Preset {
    pub name: String,
    pub changes: Changes,
}

/* ------------------------------------------------------------------ write */

fn b(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

fn numbered(n: &Numbered) -> String {
    format!("{{\"text\":{},\"numbering\":{},\"start\":{},\"padding\":{}}}", q(&n.text), b(n.numbering), n.start, n.padding)
}

fn flag(f: &Flag) -> String {
    format!("{{\"set\":{},\"value\":{}}}", b(f.set), b(f.value))
}

fn source(s: &FileSource) -> String {
    let mode = match s.mode {
        SourceMode::Remove => "remove",
        SourceMode::FromFile => "file",
        SourceMode::MatchFileName => "match",
    };
    format!("{{\"set\":{},\"mode\":{},\"value\":{},\"xml\":{}}}", b(s.set), q(mode), q(&s.value), b(s.ext_xml))
}

fn track(t: &Track, l: &LangMap) -> String {
    format!(
        "{{\"edit\":{},\"enabled\":{},\"default\":{},\"forced\":{},\"set_name\":{},\"name\":{},\"set_language\":{},\"language\":{},\"set_extra\":{},\"extra\":{}}}",
        b(t.edit),
        flag(&t.enabled),
        flag(&t.default),
        flag(&t.forced),
        b(t.set_name),
        numbered(&t.name),
        b(t.set_language),
        q(&l.code(t.language)),
        b(t.set_extra),
        q(&t.extra)
    )
}

fn by(m: AttachmentMatch) -> &'static str {
    match m {
        AttachmentMatch::Name => "name",
        AttachmentMatch::Id => "id",
        AttachmentMatch::MimeType => "mime",
    }
}

fn info(i: &AttachmentInfo) -> String {
    format!("{{\"name\":{},\"description\":{},\"mime\":{}}}", q(&i.name), q(&i.description), q(&i.mime))
}

pub fn changes_json(c: &Changes, l: &LangMap) -> String {
    let g = &c.general;
    let general = format!(
        "{{\"set_title\":{},\"title\":{},\"chapters\":{},\"tags\":{},\"set_extra\":{},\"extra\":{}}}",
        b(g.set_title),
        numbered(&g.title),
        source(&g.chapters),
        source(&g.tags),
        b(g.set_extra),
        q(&g.extra)
    );
    let m = &c.meta;
    let meta = format!(
        "{{\"set\":{},\"show\":{},\"year\":{},\"genre\":{},\"description\":{},\"season_episode\":{}}}",
        b(m.set),
        q(&m.show),
        q(&m.year),
        q(&m.genre),
        q(&m.description),
        b(m.season_episode)
    );
    let cover = format!(
        "{{\"set\":{},\"mode\":{},\"image\":{}}}",
        b(c.cover.set),
        q(if c.cover.mode == CoverMode::OneImage { "one" } else { "folder" }),
        q(&c.cover.image)
    );
    let kinds: Vec<String> = c
        .kinds
        .iter()
        .map(|k| {
            let tracks: Vec<String> = k.tracks.iter().map(|t| track(t, l)).collect();
            let rules: Vec<String> = k
                .rules
                .iter()
                .map(|r| {
                    format!(
                        "{{\"language\":{},\"name_cond\":{},\"name_text\":{},\"track\":{}}}",
                        r.language.map(|i| q(&l.code(i))).unwrap_or_else(|| "null".into()),
                        q(match r.name_cond {
                            NameCond::Anything => "any",
                            NameCond::Contains => "contains",
                            NameCond::DoesntContain => "not",
                        }),
                        q(&r.name_text),
                        track(&r.track, l)
                    )
                })
                .collect();
            format!(
                "{{\"use_rules\":{},\"only_one_default\":{},\"tracks\":[{}],\"rules\":[{}]}}",
                b(k.use_rules),
                b(k.only_one_default),
                tracks.join(","),
                rules.join(",")
            )
        })
        .collect();
    let a = &c.att;
    let add: Vec<String> = a.add.iter().map(|x| format!("{{\"file\":{},\"info\":{}}}", q(&x.file), info(&x.info))).collect();
    let rep: Vec<String> = a
        .replace
        .iter()
        .map(|x| format!("{{\"by\":{},\"original\":{},\"file\":{},\"info\":{}}}", q(by(x.by)), q(&x.original), q(&x.file), info(&x.info)))
        .collect();
    let del: Vec<String> = a.delete.iter().map(|x| format!("{{\"by\":{},\"value\":{}}}", q(by(x.by)), q(&x.value))).collect();
    format!(
        "{{\"general\":{general},\"meta\":{meta},\"cover\":{cover},\"kinds\":[{}],\"attachments\":{{\"add\":[{}],\"replace\":[{}],\"delete\":[{}]}}}}",
        kinds.join(","),
        add.join(","),
        rep.join(","),
        del.join(",")
    )
}

pub fn presets_json(p: &[Preset], l: &LangMap) -> String {
    let items: Vec<String> =
        p.iter().map(|p| format!("{{\"name\":{},\"changes\":{}}}", q(&p.name), changes_json(&p.changes, l))).collect();
    format!("[{}]", items.join(",\n"))
}

/// The settings export file: settings and presets.
pub fn export_json(settings: &[(&str, String)], presets: &[Preset], l: &LangMap) -> String {
    let s: Vec<String> = settings.iter().filter(|(k, _)| *k != "Window").map(|(k, v)| format!("{}:{}", q(k), q(v))).collect();
    format!(
        "{{\"app\":{},\"version\":{},\"settings\":{{{}}},\"presets\":{}}}\n",
        q(crate::APP_NAME),
        q(env!("CARGO_PKG_VERSION")),
        s.join(","),
        presets_json(presets, l)
    )
}

/* ------------------------------------------------------------------- read */

fn s(v: Option<&Value>, k: &str) -> String {
    v.and_then(|v| v.get(k)).and_then(Value::as_str).unwrap_or("").to_string()
}
fn bo(v: Option<&Value>, k: &str, d: bool) -> bool {
    v.and_then(|v| v.get(k)).and_then(Value::as_bool).unwrap_or(d)
}
fn n(v: Option<&Value>, k: &str, d: u32) -> u32 {
    v.and_then(|v| v.get(k)).and_then(Value::as_u64).map(|x| x as u32).unwrap_or(d)
}
fn arr<'a>(v: Option<&'a Value>, k: &str) -> &'a [Value] {
    v.and_then(|v| v.get(k)).and_then(Value::as_array).unwrap_or(&[])
}

fn r_numbered(v: Option<&Value>) -> Numbered {
    Numbered { text: s(v, "text"), numbering: bo(v, "numbering", false), start: n(v, "start", 1), padding: n(v, "padding", 1).clamp(1, 9) }
}

fn r_flag(v: Option<&Value>) -> Flag {
    Flag { set: bo(v, "set", false), value: bo(v, "value", true) }
}

fn r_source(v: Option<&Value>) -> FileSource {
    FileSource {
        set: bo(v, "set", false),
        mode: match s(v, "mode").as_str() {
            "file" => SourceMode::FromFile,
            "match" => SourceMode::MatchFileName,
            _ => SourceMode::Remove,
        },
        value: s(v, "value"),
        ext_xml: bo(v, "xml", true),
    }
}

fn r_track(v: Option<&Value>, l: &LangMap) -> Track {
    Track {
        edit: bo(v, "edit", false),
        enabled: r_flag(v.and_then(|v| v.get("enabled"))),
        default: r_flag(v.and_then(|v| v.get("default"))),
        forced: r_flag(v.and_then(|v| v.get("forced"))),
        set_name: bo(v, "set_name", false),
        name: r_numbered(v.and_then(|v| v.get("name"))),
        set_language: bo(v, "set_language", false),
        language: l.index(&s(v, "language")),
        set_extra: bo(v, "set_extra", false),
        extra: s(v, "extra"),
    }
}

fn r_by(x: &str) -> AttachmentMatch {
    match x {
        "id" => AttachmentMatch::Id,
        "mime" => AttachmentMatch::MimeType,
        _ => AttachmentMatch::Name,
    }
}

fn r_info(v: Option<&Value>) -> AttachmentInfo {
    AttachmentInfo { name: s(v, "name"), description: s(v, "description"), mime: s(v, "mime") }
}

pub fn changes_from(v: &Value, l: &LangMap) -> Changes {
    let und = l.index("und");
    let mut c = Changes::new(und);
    let g = v.get("general");
    c.general = General {
        set_title: bo(g, "set_title", false),
        title: r_numbered(g.and_then(|g| g.get("title"))),
        chapters: r_source(g.and_then(|g| g.get("chapters"))),
        tags: r_source(g.and_then(|g| g.get("tags"))),
        set_extra: bo(g, "set_extra", false),
        extra: s(g, "extra"),
    };
    let m = v.get("meta");
    c.meta = MetaTags {
        set: bo(m, "set", false),
        show: s(m, "show"),
        year: s(m, "year"),
        genre: s(m, "genre"),
        description: s(m, "description"),
        season_episode: bo(m, "season_episode", true),
    };
    let cv = v.get("cover");
    c.cover = Cover {
        set: bo(cv, "set", false),
        mode: if s(cv, "mode") == "one" { CoverMode::OneImage } else { CoverMode::FromFolder },
        image: s(cv, "image"),
    };
    for (i, k) in arr(Some(v), "kinds").iter().take(3).enumerate() {
        let k = Some(k);
        let mut kc = KindChanges::new(und);
        kc.use_rules = bo(k, "use_rules", false);
        kc.only_one_default = bo(k, "only_one_default", false);
        let tracks: Vec<Track> = arr(k, "tracks").iter().map(|t| r_track(Some(t), l)).collect();
        if !tracks.is_empty() {
            kc.tracks = tracks;
        }
        kc.rules = arr(k, "rules")
            .iter()
            .map(|r| {
                let r = Some(r);
                let lang = s(r, "language");
                let mut track = r_track(r.and_then(|r| r.get("track")), l);
                track.edit = true;
                Rule {
                    language: (!lang.is_empty()).then(|| l.index(&lang)),
                    name_cond: match s(r, "name_cond").as_str() {
                        "contains" => NameCond::Contains,
                        "not" => NameCond::DoesntContain,
                        _ => NameCond::Anything,
                    },
                    name_text: s(r, "name_text"),
                    track,
                }
            })
            .collect();
        c.kinds[i] = kc;
    }
    let a = v.get("attachments");
    c.att = Attachments {
        add: arr(a, "add").iter().map(|x| AddAttachment { file: s(Some(x), "file"), info: r_info(x.get("info")) }).collect(),
        replace: arr(a, "replace")
            .iter()
            .map(|x| ReplaceAttachment {
                by: r_by(&s(Some(x), "by")),
                original: s(Some(x), "original"),
                file: s(Some(x), "file"),
                info: r_info(x.get("info")),
            })
            .collect(),
        delete: arr(a, "delete").iter().map(|x| DeleteAttachment { by: r_by(&s(Some(x), "by")), value: s(Some(x), "value") }).collect(),
    };
    c
}

pub fn presets_from(text: &str, l: &LangMap) -> Vec<Preset> {
    let Ok(v) = json::parse(text) else { return Vec::new() };
    presets_from_value(&v, l)
}

fn presets_from_value(v: &Value, l: &LangMap) -> Vec<Preset> {
    v.as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?.to_string();
            Some(Preset { name, changes: changes_from(p.get("changes")?, l) })
        })
        .collect()
}

/// Read an export file: (settings, presets)
pub fn import_json(text: &str, l: &LangMap) -> Result<(Vec<(String, String)>, Vec<Preset>), String> {
    let v = json::parse(text).map_err(|e| format!("This isn't a settings file ({e})"))?;
    let app = v.get("app").and_then(Value::as_str).unwrap_or("");
    if app != crate::APP_NAME && app != "Flash MKV Editor" {
        return Err("This isn't a Flash Metadata Editor settings file".into());
    }
    let settings = match v.get("settings") {
        Some(Value::Obj(items)) => items.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect(),
        _ => Vec::new(),
    };
    let presets = v.get("presets").map(|p| presets_from_value(p, l)).unwrap_or_default();
    Ok((settings, presets))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_roundtrip() {
        let codes = ["und", "eng", "jpn"];
        let l = LangMap { codes: &codes };
        let mut c = Changes::new(0);
        c.general.set_title = true;
        c.general.title.text = "{show} \"x\"".into();
        c.meta.set = true;
        c.meta.genre = "Anime".into();
        c.cover.set = true;
        c.kinds[1].use_rules = true;
        c.kinds[1].only_one_default = true;
        let mut r = Rule::new(0);
        r.language = Some(2);
        r.name_cond = NameCond::Contains;
        r.name_text = "Main".into();
        r.track.default.set = true;
        c.kinds[1].rules.push(r);
        c.kinds[2].tracks[0].set_language = true;
        c.kinds[2].tracks[0].language = 1;
        c.att.delete.push(DeleteAttachment { by: AttachmentMatch::MimeType, value: "font/ttf".into() });
        let presets = vec![Preset { name: "Anime: JP audio".into(), changes: c.clone() }];
        let text = presets_json(&presets, &l);
        let back = presets_from(&text, &l);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Anime: JP audio");
        // compare by serialising again
        assert_eq!(changes_json(&back[0].changes, &l), changes_json(&c, &l));

        let exp = export_json(&[("Theme", "dark".into())], &presets, &l);
        let (settings, p) = import_json(&exp, &l).unwrap();
        assert_eq!(settings, vec![("Theme".to_string(), "dark".to_string())]);
        assert_eq!(p.len(), 1);
    }
}
