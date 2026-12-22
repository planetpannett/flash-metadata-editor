//! Works out, for every file, exactly what will change: the before → after
//! lines shown on the Preview page, what can't be done for that file type, and
//! the operation to run (mkvpropedit arguments for Matroska, a direct edit for
//! MP4 / MOV) together with what's needed to undo it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::model::{
    attachment_args, file_stem, pad_number, path_without_ext, same_language, split_args, AttachmentMatch, Changes,
    CoverMode, Format, KindChanges, SourceMode, Track, TrackKind,
};
use crate::mp4;
use crate::names;
use crate::probe::{is_cover_name, Attachment, FileInfo, TrackInfo};

pub const KINDS: [TrackKind; 3] = [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle];

/// Language codes and names (indices into data::LANGUAGES).
pub struct Langs<'a> {
    pub codes: &'a [&'static str],
    pub names: &'a [&'static str],
}

impl Langs<'_> {
    pub fn code(&self, i: usize) -> String {
        self.codes.get(i).map(|c| c.to_string()).unwrap_or_else(|| "und".into())
    }
    pub fn name(&self, code: &str) -> String {
        self.codes
            .iter()
            .position(|c| *c == code)
            .or_else(|| self.codes.iter().position(|c| same_language(c, code)))
            .map(|i| self.names[i].to_string())
            .unwrap_or_else(|| code.to_string())
    }
}

/// One change shown on the Preview page.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// "Title", "Audio 1 · English", "Tags", ...
    pub what: String,
    /// "name", "default", ... (empty for whole-item changes)
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Default)]
pub struct MkvOp {
    pub args: Vec<String>,
    /// Matroska tags XML to write to a file first (its path replaces {tags_xml})
    pub tags_xml: Option<String>,
    /// before editing, save the chapters / tags (for undo)
    pub save_chapters: bool,
    pub save_tags: bool,
    /// attachments that may be removed or replaced: saved first
    pub save_attachments: Vec<Attachment>,
    /// attachments before the edit, when they change (undo puts them back)
    pub attachments_before: Option<Vec<Attachment>>,
    /// mkvpropedit arguments that undo the edit ({backup} = this file's backup folder)
    pub undo_args: Vec<String>,
    /// false when extra parameters were used (those can't be undone)
    pub undo_complete: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Mp4Op {
    pub edit: mp4::Edit,
    /// cover image to read and embed
    pub cover: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Op {
    Nothing,
    Mkv(MkvOp),
    Mp4(Mp4Op),
}

#[derive(Clone, Debug)]
pub struct FilePlan {
    pub file: PathBuf,
    pub format: Option<Format>,
    pub lines: Vec<Line>,
    /// changes that can't be made to this file (shown as skipped)
    pub notes: Vec<String>,
    /// the file couldn't be read
    pub error: Option<String>,
    pub op: Op,
}

impl FilePlan {
    pub fn will_change(&self) -> bool {
        self.error.is_none() && !self.lines.is_empty() && !matches!(self.op, Op::Nothing)
    }
}

/// Totals for the Preview page and the bottom bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub files_changing: usize,
    pub changes: usize,
    pub unchanged: usize,
    pub unsupported: usize,
    pub unreadable: usize,
    pub waiting: usize,
}

pub fn summarise(plans: &[FilePlan]) -> Summary {
    let mut s = Summary::default();
    for p in plans {
        if p.error.is_some() {
            s.unreadable += 1;
        } else if p.will_change() {
            s.files_changing += 1;
            s.changes += p.lines.len();
        } else {
            s.unchanged += 1;
        }
        s.unsupported += p.notes.len();
    }
    s
}

/* ----------------------------------------------------------------- helpers */

fn yes_no(b: bool) -> String {
    if b { "Yes" } else { "No" }.to_string()
}

fn quoted(s: &str) -> String {
    if s.is_empty() {
        "(none)".into()
    } else {
        format!("\"{s}\"")
    }
}

const COVER_NAMES: &[&str] = &["cover", "poster", "folder"];

/// cover.jpg / poster.jpg / folder.jpg (or .png, .jpeg) in a folder.
pub fn find_cover(dir: &Path) -> Option<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return None };
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let (Some(stem), Some(ext)) = (p.file_stem().and_then(|s| s.to_str()), p.extension().and_then(|s| s.to_str())) else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        if let Some(rank) = COVER_NAMES.iter().position(|n| stem.eq_ignore_ascii_case(n)) {
            found.push((rank, p));
        }
    }
    found.sort();
    found.into_iter().next().map(|(_, p)| p)
}

pub fn is_png(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("png")).unwrap_or(false)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Matroska tags for a show / episode. Uses the names ffmpeg-based players
/// (Plex, Jellyfin, Kodi) read; a collection-level TITLE would be shown as the
/// file's title by them, so the show goes in SHOW.
pub fn tags_xml(t: &mp4::Tags) -> String {
    let simple = |name: &str, v: &str| format!("      <Simple><Name>{name}</Name><String>{}</String></Simple>\n", xml_escape(v));
    let mut body = String::new();
    if let Some(v) = &t.show {
        body.push_str(&simple("SHOW", v));
    }
    if let Some(s) = t.season {
        body.push_str(&simple("SEASON_NUMBER", &s.to_string()));
    }
    if let Some(e) = t.episode {
        body.push_str(&simple("EPISODE_SORT", &e.to_string()));
    }
    if let Some(v) = &t.year {
        body.push_str(&simple("DATE_RELEASED", v));
    }
    if let Some(v) = &t.genre {
        body.push_str(&simple("GENRE", v));
    }
    if let Some(v) = &t.description {
        body.push_str(&simple("DESCRIPTION", v));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE Tags SYSTEM \"matroskatags.dtd\">\n<Tags>\n  <Tag>\n    <Targets><TargetTypeValue>50</TargetTypeValue></Targets>\n{body}  </Tag>\n</Tags>\n"
    )
}

fn tags_summary(t: &mp4::Tags) -> String {
    let mut parts = Vec::new();
    if let Some(v) = &t.show {
        parts.push(v.clone());
    }
    match (t.season, t.episode) {
        (Some(s), Some(e)) => parts.push(format!("S{s} E{e}")),
        (Some(s), None) => parts.push(format!("Season {s}")),
        (None, Some(e)) => parts.push(format!("Episode {e}")),
        _ => {}
    }
    if let Some(v) = &t.year {
        parts.push(v.clone());
    }
    if let Some(v) = &t.genre {
        parts.push(v.clone());
    }
    if t.description.is_some() {
        parts.push("description".into());
    }
    parts.join(" · ")
}

/// What one track should become (None = leave as it is).
#[derive(Clone, Debug, Default)]
struct Want {
    enabled: Option<bool>,
    default: Option<bool>,
    forced: Option<bool>,
    name: Option<String>,
    language: Option<String>,
    extra: Vec<String>,
}

impl Want {
    fn merge(&mut self, t: &Track, name: Option<String>, langs: &Langs) {
        if t.enabled.set {
            self.enabled = Some(t.enabled.value);
        }
        if t.default.set {
            self.default = Some(t.default.value);
        }
        if t.forced.set {
            self.forced = Some(t.forced.value);
        }
        if t.set_name {
            self.name = name;
        }
        if t.set_language {
            self.language = Some(langs.code(t.language));
        }
        if t.set_extra && !t.extra.trim().is_empty() {
            self.extra.extend(split_args(&t.extra));
        }
    }
}

/// Running {num} counters, one per title / track slot / rule.
#[derive(Default)]
pub struct Counters {
    title: u32,
    started: bool,
    slots: HashMap<(usize, usize, bool), u32>,
}

fn next_num(c: &mut HashMap<(usize, usize, bool), u32>, key: (usize, usize, bool), t: &Track) -> String {
    let n = c.entry(key).or_insert(t.name.start);
    let s = pad_number(t.name.padding, *n);
    *n += 1;
    s
}

fn track_name(t: &Track, num: Option<String>, parts: &names::NameParts, stem: &str) -> String {
    let mut s = t.name.text.clone();
    if let Some(n) = num {
        s = s.replace("{num}", &n);
    }
    names::fill(&s, parts, stem)
}

/// Which tracks each rule matches in a file: (rule index -> track positions within the kind)
pub fn rule_hits(kc: &KindChanges, kind: TrackKind, info: &FileInfo, langs: &Langs) -> Vec<Vec<usize>> {
    let tracks: Vec<&TrackInfo> = info.of_kind(kind);
    let code = |i: usize| langs.code(i);
    kc.rules
        .iter()
        .map(|r| {
            tracks.iter().enumerate().filter(|(_, t)| r.matches(&t.language, &t.name, &code)).map(|(n, _)| n).collect()
        })
        .collect()
}

/* -------------------------------------------------------------------- plan */

pub fn plan_all(
    files: &[PathBuf],
    info: &dyn Fn(&Path) -> Option<Result<FileInfo, String>>,
    ch: &Changes,
    langs: &Langs,
) -> Vec<FilePlan> {
    let mut counters = Counters::default();
    let mut covers: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    files
        .iter()
        .map(|f| match info(f) {
            Some(Ok(i)) => plan_file(f, &i, ch, langs, &mut counters, &mut covers),
            Some(Err(e)) => FilePlan {
                file: f.clone(),
                format: Format::of(f),
                lines: Vec::new(),
                notes: Vec::new(),
                error: Some(e),
                op: Op::Nothing,
            },
            None => FilePlan {
                file: f.clone(),
                format: Format::of(f),
                lines: Vec::new(),
                notes: Vec::new(),
                error: Some("Still being read".into()),
                op: Op::Nothing,
            },
        })
        .collect()
}

fn plan_file(
    file: &Path,
    info: &FileInfo,
    ch: &Changes,
    langs: &Langs,
    counters: &mut Counters,
    covers: &mut HashMap<PathBuf, Option<PathBuf>>,
) -> FilePlan {
    let mkv = info.format == Format::Matroska;
    let stem = file_stem(file);
    let parts = names::parse(&stem);
    let mut lines: Vec<Line> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut m = MkvOp { undo_complete: true, ..Default::default() };
    let mut e = Mp4Op::default();
    let mut undo_info: Vec<String> = Vec::new();
    let mut attachments_change = false;
    let fmt_name = if mkv { "MKV" } else { "MP4 / MOV" };

    /* ---- tags / chapters from files (MKV only) */
    let g = &ch.general;
    if g.tags.set || g.chapters.set {
        if !mkv {
            if g.chapters.set {
                notes.push("Chapters: only MKV files can be changed, skipped".into());
            }
            if g.tags.set {
                notes.push("Tags from a file: only MKV files, skipped".into());
            }
        } else {
            for (flag, src, what, had) in [
                ("--tags", &g.tags, "Tags", info.has_global_tags || info.has_track_tags),
                ("--chapters", &g.chapters, "Chapters", info.has_chapters),
            ] {
                if !src.set {
                    continue;
                }
                let ext = if src.ext_xml { ".xml" } else { ".txt" };
                let value = match src.mode {
                    SourceMode::Remove => String::new(),
                    SourceMode::FromFile => src.value.trim().to_string(),
                    SourceMode::MatchFileName => format!("{}{}{}", path_without_ext(file), src.value, ext),
                };
                if !value.is_empty() && !Path::new(&value).is_file() {
                    notes.push(format!("{what}: {} wasn't found, skipped", short_path(&value)));
                    continue;
                }
                if value.is_empty() && !had {
                    continue; // nothing to remove
                }
                let after = if value.is_empty() { "(removed)".to_string() } else { short_path(&value) };
                lines.push(Line { what: what.into(), field: String::new(), before: if had { "existing".into() } else { "(none)".into() }, after });
                m.args.push(flag.into());
                if flag == "--tags" {
                    m.args.push(format!("all:{value}"));
                    m.save_tags = had;
                    undo_info.push("--tags".into());
                    undo_info.push(if had { "all:{backup}/tags.xml".into() } else { "all:".into() });
                } else {
                    m.args.push(value);
                    m.save_chapters = had;
                    undo_info.push("--chapters".into());
                    undo_info.push(if had { "{backup}/chapters.xml".into() } else { String::new() });
                }
            }
        }
    }

    /* ---- title */
    if g.set_title {
        let mut title = g.title.text.clone();
        if g.title.numbering {
            if !counters.started {
                counters.title = g.title.start;
                counters.started = true;
            }
            title = title.replace("{num}", &pad_number(g.title.padding, counters.title));
            counters.title += 1;
        }
        let title = names::fill(&title, &parts, &stem).trim().to_string();
        if title != info.title {
            lines.push(Line { what: "Title".into(), field: String::new(), before: quoted(&info.title), after: quoted(&title) });
            if mkv {
                m.args.extend(["--edit".into(), "info".into()]);
                if title.is_empty() {
                    m.args.extend(["--delete".into(), "title".into()]);
                } else {
                    m.args.extend(["--set".into(), format!("title={title}")]);
                }
                undo_info.extend(["--edit".into(), "info".into()]);
                if info.title.is_empty() {
                    undo_info.extend(["--delete".into(), "title".into()]);
                } else {
                    undo_info.extend(["--set".into(), format!("title={}", info.title)]);
                }
            } else {
                e.edit.title = Some(title);
            }
        }
    }
    if g.set_extra && !g.extra.trim().is_empty() {
        if mkv {
            m.args.extend(split_args(&g.extra));
            m.undo_complete = false;
            lines.push(Line { what: "Extra parameters".into(), field: String::new(), before: String::new(), after: g.extra.trim().into() });
        } else {
            notes.push("Extra parameters: only for MKV files, skipped".into());
        }
    }

    /* ---- show tags */
    if ch.meta.set {
        let t = &ch.meta;
        let pick = |own: &str, from_name: String| -> Option<String> {
            if !own.trim().is_empty() {
                Some(own.trim().to_string())
            } else if !from_name.is_empty() {
                Some(from_name)
            } else {
                None
            }
        };
        let want = mp4::Tags {
            show: pick(&t.show, parts.show.clone()),
            year: pick(&t.year, parts.year.map(|y| y.to_string()).unwrap_or_default()),
            genre: (!t.genre.trim().is_empty()).then(|| t.genre.trim().to_string()),
            description: (!t.description.trim().is_empty()).then(|| t.description.trim().to_string()),
            season: if t.season_episode { parts.season } else { None },
            episode: if t.season_episode { parts.episode } else { None },
        };
        if want != mp4::Tags::default() {
            if mkv {
                if g.tags.set {
                    notes.push("Show tags: the tags file chosen under \"Tags from a file\" is used instead".into());
                } else {
                    lines.push(Line { what: "Tags".into(), field: String::new(), before: if info.has_global_tags { "existing".into() } else { "(none)".into() }, after: tags_summary(&want) });
                    m.args.extend(["--tags".into(), "global:{tags_xml}".into()]);
                    m.tags_xml = Some(tags_xml(&want));
                    let had = info.has_global_tags;
                    m.save_tags = had;
                    undo_info.push("--tags".into());
                    undo_info.push(if had { "all:{backup}/tags.xml".into() } else { "global:".into() });
                }
            } else {
                let cur = info.tags.clone().unwrap_or_default();
                let mut out = mp4::Tags::default();
                let mut diff = |what: &str, before: Option<String>, after: Option<String>| -> bool {
                    match after {
                        Some(a) if Some(&a) != before.as_ref() => {
                            lines.push(Line { what: "Tags".into(), field: what.into(), before: before.map(|b| quoted(&b)).unwrap_or_else(|| "(none)".into()), after: quoted(&a) });
                            true
                        }
                        _ => false,
                    }
                };
                if diff("show", cur.show.clone(), want.show.clone()) {
                    out.show = want.show.clone();
                }
                if diff("season", cur.season.map(|v| v.to_string()), want.season.map(|v| v.to_string())) {
                    out.season = want.season;
                }
                if diff("episode", cur.episode.map(|v| v.to_string()), want.episode.map(|v| v.to_string())) {
                    out.episode = want.episode;
                }
                if diff("year", cur.year.clone(), want.year.clone()) {
                    out.year = want.year.clone();
                }
                if diff("genre", cur.genre.clone(), want.genre.clone()) {
                    out.genre = want.genre.clone();
                }
                if diff("description", cur.description.clone(), want.description.clone()) {
                    out.description = want.description.clone();
                }
                e.edit.tags = out;
            }
        }
    }

    /* ---- cover art */
    if ch.cover.set {
        let img = match ch.cover.mode {
            CoverMode::OneImage => {
                let p = PathBuf::from(ch.cover.image.trim());
                (!ch.cover.image.trim().is_empty() && p.is_file()).then_some(p)
            }
            CoverMode::FromFolder => {
                let dir = file.parent().map(|d| d.to_path_buf()).unwrap_or_default();
                covers.entry(dir.clone()).or_insert_with(|| find_cover(&dir)).clone()
            }
        };
        match img {
            None => notes.push(match ch.cover.mode {
                CoverMode::OneImage => "Cover art: choose an image first, skipped".into(),
                CoverMode::FromFolder => "Cover art: no cover.jpg, poster.jpg or folder.jpg in this folder, skipped".into(),
            }),
            Some(img) => {
                let name = img.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                lines.push(Line { what: "Cover art".into(), field: String::new(), before: if info.has_cover { "existing cover".into() } else { "(none)".into() }, after: name });
                if mkv {
                    let png = is_png(&img);
                    let mut seen = Vec::new();
                    for a in info.attachments.iter().filter(|a| is_cover_name(&a.name)) {
                        if !seen.contains(&a.name) {
                            m.args.extend(["--delete-attachment".into(), format!("name:{}", a.name)]);
                            seen.push(a.name.clone());
                        }
                        m.save_attachments.push(a.clone());
                    }
                    m.args.extend([
                        "--attachment-name".into(),
                        if png { "cover.png" } else { "cover.jpg" }.into(),
                        "--attachment-mime-type".into(),
                        if png { "image/png" } else { "image/jpeg" }.into(),
                        "--add-attachment".into(),
                        img.to_string_lossy().to_string(),
                    ]);
                    attachments_change = true;
                } else {
                    e.cover = Some(img);
                }
            }
        }
    }

    /* ---- attachments page (MKV only) */
    if ch.attachment_count() > 0 {
        if !mkv {
            notes.push("Attachments: only MKV files have attachments, skipped".into());
        } else {
            let a = &ch.att;
            for d in &a.delete {
                lines.push(Line { what: "Attachment".into(), field: "delete".into(), before: format!("{}: {}", d.by.label(), d.value), after: "(deleted)".into() });
            }
            for r in &a.replace {
                lines.push(Line { what: "Attachment".into(), field: "replace".into(), before: format!("{}: {}", r.by.label(), r.original), after: short_path(&r.file) });
            }
            for ad in &a.add {
                lines.push(Line { what: "Attachment".into(), field: "add".into(), before: String::new(), after: short_path(&ad.file) });
            }
            let matches = |by: AttachmentMatch, v: &str, at: &Attachment| match by {
                AttachmentMatch::Name => at.name == v,
                AttachmentMatch::Id => v.trim().parse::<u64>().map(|id| id == at.id).unwrap_or(false),
                AttachmentMatch::MimeType => at.mime == v,
            };
            for at in &info.attachments {
                let hit = a.delete.iter().any(|d| matches(d.by, &d.value, at)) || a.replace.iter().any(|r| matches(r.by, &r.original, at));
                if hit && !m.save_attachments.iter().any(|s| s.id == at.id) {
                    m.save_attachments.push(at.clone());
                }
            }
            m.args.extend(attachment_args(a));
            attachments_change = true;
        }
    }
    if attachments_change {
        m.attachments_before = Some(info.attachments.clone());
    }

    /* ---- tracks */
    let mut forced_note = false;
    let mut extra_note = false;
    for (k, kind) in KINDS.iter().enumerate() {
        let kc = &ch.kinds[k];
        if kc.change_count() == 0 {
            continue;
        }
        let tracks: Vec<&TrackInfo> = info.of_kind(*kind);
        let mut wants: Vec<Want> = vec![Want::default(); tracks.len()];
        if kc.use_rules {
            let hits = rule_hits(kc, *kind, info, langs);
            for (ri, rule) in kc.rules.iter().enumerate() {
                for &n in &hits[ri] {
                    let num = (rule.track.set_name && rule.track.name.numbering)
                        .then(|| next_num(&mut counters.slots, (k, ri, true), &rule.track));
                    let name = track_name(&rule.track, num, &parts, &stem);
                    wants[n].merge(&rule.track, Some(name), langs);
                }
            }
        } else {
            for (n, t) in kc.tracks.iter().enumerate() {
                if t.change_count() == 0 {
                    continue;
                }
                if n >= tracks.len() {
                    notes.push(format!("{} track {}: this file has only {}, skipped", kind.label(), n + 1, tracks.len()));
                    continue;
                }
                let num = (t.set_name && t.name.numbering).then(|| next_num(&mut counters.slots, (k, n, false), t));
                let name = track_name(t, num, &parts, &stem);
                wants[n].merge(t, Some(name), langs);
            }
        }
        if kc.only_one_default {
            if let Some(first) = wants.iter().position(|w| w.default == Some(true)) {
                for (n, w) in wants.iter_mut().enumerate() {
                    if n != first {
                        w.default = Some(false);
                    }
                }
            }
        }

        for (n, (t, w)) in tracks.iter().zip(wants.iter()).enumerate() {
            let what = format!("{} {} · {}", kind.label(), n + 1, langs.name(&t.language));
            let mut targs: Vec<String> = Vec::new();
            let mut tundo: Vec<String> = Vec::new();
            let mut push = |field: &str, before: String, after: String| {
                lines.push(Line { what: what.clone(), field: field.into(), before, after });
            };
            if mkv {
                let mut flag = |field: &str, key: &str, cur: bool, want: Option<bool>| {
                    if let Some(v) = want {
                        if v != cur {
                            push(field, yes_no(cur), yes_no(v));
                            targs.extend(["--set".into(), format!("{key}={}", u8::from(v))]);
                            tundo.extend(["--set".into(), format!("{key}={}", u8::from(cur))]);
                        }
                    }
                };
                flag("enabled", "flag-enabled", t.enabled, w.enabled);
                flag("default", "flag-default", t.default, w.default);
                flag("forced", "flag-forced", t.forced, w.forced);
                if let Some(name) = &w.name {
                    if *name != t.name {
                        push("name", quoted(&t.name), quoted(name));
                        if name.is_empty() {
                            targs.extend(["--delete".into(), "name".into()]);
                        } else {
                            targs.extend(["--set".into(), format!("name={name}")]);
                        }
                        if t.name.is_empty() {
                            tundo.extend(["--delete".into(), "name".into()]);
                        } else {
                            tundo.extend(["--set".into(), format!("name={}", t.name)]);
                        }
                    }
                }
                if let Some(lang) = &w.language {
                    if !same_language(lang, &t.language) {
                        push("language", langs.name(&t.language), langs.name(lang));
                        targs.extend(["--set".into(), format!("language={lang}")]);
                        tundo.extend(["--set".into(), format!("language={}", t.language)]);
                    }
                }
                if !w.extra.is_empty() {
                    push("extra parameters", String::new(), w.extra.join(" "));
                    targs.extend(w.extra.iter().cloned());
                    m.undo_complete = false;
                }
                if !targs.is_empty() {
                    let sel = if t.number > 0 { format!("track:@{}", t.number) } else { format!("track:{}{}", kind.prefix(), n + 1) };
                    m.args.extend(["--edit".into(), sel.clone()]);
                    m.args.extend(targs);
                    if !tundo.is_empty() {
                        undo_info.extend(["--edit".into(), sel]);
                        undo_info.extend(tundo);
                    }
                }
            } else {
                // MP4: "default" and "enabled" are the same switch
                let want_on = w.default.or(w.enabled);
                let mut te = mp4::TrackEdit { index: t.number as usize, ..Default::default() };
                if let Some(v) = want_on {
                    if v != t.enabled {
                        push("default", yes_no(t.enabled), yes_no(v));
                        te.enabled = Some(v);
                    }
                }
                if w.forced.is_some() && !forced_note {
                    notes.push("Forced flag: not supported in MP4 / MOV files, skipped".into());
                    forced_note = true;
                }
                if !w.extra.is_empty() && !extra_note {
                    notes.push("Extra parameters: only for MKV files, skipped".into());
                    extra_note = true;
                }
                if let Some(name) = &w.name {
                    if *name != t.name {
                        push("name", quoted(&t.name), quoted(name));
                        te.name = Some(name.clone());
                    }
                }
                if let Some(lang) = &w.language {
                    if !same_language(lang, &t.language) {
                        push("language", langs.name(&t.language), langs.name(lang));
                        te.language = Some(lang.clone());
                    }
                }
                if te.enabled.is_some() || te.name.is_some() || te.language.is_some() {
                    e.edit.tracks.push(te);
                }
            }
        }
    }
    let _ = fmt_name;

    let op = if lines.is_empty() {
        Op::Nothing
    } else if mkv {
        m.undo_args = undo_info;
        Op::Mkv(m)
    } else {
        Op::Mp4(e)
    };
    FilePlan { file: file.to_path_buf(), format: Some(info.format), lines, notes, error: None, op }
}

fn short_path(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rule;

    const CODES: [&str; 4] = ["und", "eng", "jpn", "ger"];
    const NAMES: [&str; 4] = ["Undetermined", "English", "Japanese", "German"];

    fn langs() -> Langs<'static> {
        Langs { codes: &CODES, names: &NAMES }
    }

    fn track(kind: TrackKind, lang: &str, name: &str, default: bool, number: u64) -> TrackInfo {
        TrackInfo {
            kind,
            codec: "AAC".into(),
            language: lang.into(),
            name: name.into(),
            default,
            forced: false,
            enabled: true,
            channels: Some(2),
            dimensions: String::new(),
            number,
        }
    }

    fn mkv_info() -> FileInfo {
        FileInfo {
            title: "Old".into(),
            tracks: vec![
                track(TrackKind::Video, "und", "", true, 1),
                track(TrackKind::Audio, "eng", "Commentary", true, 2),
                track(TrackKind::Audio, "eng", "", false, 3),
                track(TrackKind::Audio, "jpn", "", true, 4),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn rules_and_one_default() {
        let mut ch = Changes::new(0);
        let a = &mut ch.kinds[1];
        a.use_rules = true;
        a.only_one_default = true;
        let mut r = Rule::new(0);
        r.language = Some(1);
        r.name_cond = crate::model::NameCond::DoesntContain;
        r.name_text = "commentary".into();
        r.track.default.set = true;
        r.track.default.value = true;
        a.rules.push(r);
        let f = PathBuf::from("/x/Show - S01E02 - Two.mkv");
        let info = mkv_info();
        let plans = plan_all(&[f], &|_| Some(Ok(info.clone())), &ch, &langs());
        let p = &plans[0];
        assert!(p.will_change());
        let Op::Mkv(m) = &p.op else { panic!() };
        // track 3 (eng, no "commentary") becomes default; 2 and 4 stop being default
        assert_eq!(
            m.args,
            vec![
                "--edit", "track:@2", "--set", "flag-default=0", "--edit", "track:@3", "--set", "flag-default=1", "--edit",
                "track:@4", "--set", "flag-default=0"
            ]
        );
        assert_eq!(m.undo_args[..4], ["--edit", "track:@2", "--set", "flag-default=1"]);
        assert_eq!(p.lines.len(), 3);
    }

    #[test]
    fn title_pattern_and_unchanged() {
        let mut ch = Changes::new(0);
        ch.general.set_title = true;
        ch.general.title.text = "{show} - S{season}E{episode} - {episode_title}".into();
        let f = PathBuf::from("/x/The Expanse - S01E05 - Back to the Butcher.mkv");
        let mut info = mkv_info();
        let plans = plan_all(&[f.clone()], &|_| Some(Ok(info.clone())), &ch, &langs());
        let Op::Mkv(m) = &plans[0].op else { panic!() };
        assert_eq!(m.args, vec!["--edit", "info", "--set", "title=The Expanse - S01E05 - Back to the Butcher"]);
        assert_eq!(m.undo_args, vec!["--edit", "info", "--set", "title=Old"]);
        // already right: nothing to do
        info.title = "The Expanse - S01E05 - Back to the Butcher".into();
        let plans = plan_all(&[f], &|_| Some(Ok(info.clone())), &ch, &langs());
        assert!(!plans[0].will_change());
    }

    #[test]
    fn mp4_forced_skipped_and_default_is_enabled() {
        let mut ch = Changes::new(0);
        let s = &mut ch.kinds[1].tracks[0];
        s.edit = true;
        s.forced.set = true;
        s.default.set = true;
        s.default.value = false;
        let mut info = mkv_info();
        info.format = Format::Mp4;
        info.tracks[1].number = 7;
        let plans = plan_all(&[PathBuf::from("a.mp4")], &|_| Some(Ok(info.clone())), &ch, &langs());
        let p = &plans[0];
        assert_eq!(p.notes.len(), 1);
        let Op::Mp4(e) = &p.op else { panic!() };
        assert_eq!(e.edit.tracks.len(), 1);
        assert_eq!(e.edit.tracks[0].index, 7);
        assert_eq!(e.edit.tracks[0].enabled, Some(false));
    }

    #[test]
    fn xml() {
        let t = mp4::Tags { show: Some("A & B".into()), season: Some(1), episode: Some(2), ..Default::default() };
        let x = tags_xml(&t);
        assert!(x.contains("<String>A &amp; B</String>"));
        assert!(x.contains("<Name>SEASON_NUMBER</Name><String>1</String>"));
    }
}
