//! Everything the user can set: the changes to make to every file.

use std::path::{Path, PathBuf};

/// Every file type the app can edit.
pub const ALL_EXTS: &[&str] = &["mkv", "webm", "mp4", "m4v", "mov", "mk3d"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Matroska,
    Mp4,
}

impl Format {
    pub fn of(p: &Path) -> Option<Format> {
        let e = p.extension()?.to_str()?.to_ascii_lowercase();
        match e.as_str() {
            "mkv" | "mk3d" | "webm" => Some(Format::Matroska),
            "mp4" | "m4v" | "mov" => Some(Format::Mp4),
            _ => None,
        }
    }
}

/// Short badge text for a file: "MKV", "WEBM", "MP4", "M4V", "MOV".
pub fn badge(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_uppercase()).unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

impl TrackKind {
    pub fn prefix(self) -> char {
        match self {
            TrackKind::Video => 'v',
            TrackKind::Audio => 'a',
            TrackKind::Subtitle => 's',
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            TrackKind::Video => "Video",
            TrackKind::Audio => "Audio",
            TrackKind::Subtitle => "Subtitle",
        }
    }
}

/// Text with optional {num} numbering.
#[derive(Clone, Debug)]
pub struct Numbered {
    pub text: String,
    pub numbering: bool,
    pub start: u32,
    pub padding: u32,
}

impl Default for Numbered {
    fn default() -> Self {
        Self { text: String::new(), numbering: false, start: 1, padding: 1 }
    }
}

/// A Yes/No flag that is only written when `set` is on.
#[derive(Clone, Debug)]
pub struct Flag {
    pub set: bool,
    pub value: bool,
}

impl Default for Flag {
    fn default() -> Self {
        Self { set: false, value: true }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub edit: bool,
    pub enabled: Flag,
    pub default: Flag,
    pub forced: Flag,
    pub set_name: bool,
    pub name: Numbered,
    pub set_language: bool,
    /// index into data::LANGUAGES
    pub language: usize,
    pub set_extra: bool,
    pub extra: String,
}

impl Track {
    pub fn new(default_language: usize) -> Self {
        Self {
            edit: false,
            enabled: Flag::default(),
            default: Flag::default(),
            forced: Flag::default(),
            set_name: false,
            name: Numbered::default(),
            set_language: false,
            language: default_language,
            set_extra: false,
            extra: String::new(),
        }
    }

    /// Number of individual changes this track would make.
    pub fn change_count(&self) -> usize {
        if !self.edit {
            return 0;
        }
        [self.enabled.set, self.default.set, self.forced.set, self.set_name, self.set_language]
            .iter()
            .filter(|b| **b)
            .count()
            + usize::from(self.set_extra && !self.extra.trim().is_empty())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceMode {
    Remove,
    FromFile,
    MatchFileName,
}

#[derive(Clone, Debug)]
pub struct FileSource {
    pub set: bool,
    pub mode: SourceMode,
    /// file path (FromFile) or suffix (MatchFileName)
    pub value: String,
    /// ".xml" or ".txt" for MatchFileName
    pub ext_xml: bool,
}

impl Default for FileSource {
    fn default() -> Self {
        Self { set: false, mode: SourceMode::Remove, value: String::new(), ext_xml: true }
    }
}

#[derive(Clone, Debug, Default)]
pub struct General {
    pub set_title: bool,
    pub title: Numbered,
    pub chapters: FileSource,
    pub tags: FileSource,
    pub set_extra: bool,
    pub extra: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttachmentMatch {
    Name,
    Id,
    MimeType,
}

impl AttachmentMatch {
    pub fn label(self) -> &'static str {
        match self {
            AttachmentMatch::Name => "Name",
            AttachmentMatch::Id => "ID",
            AttachmentMatch::MimeType => "MIME type",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AttachmentInfo {
    pub name: String,
    pub description: String,
    pub mime: String,
}

#[derive(Clone, Debug)]
pub struct AddAttachment {
    pub file: String,
    pub info: AttachmentInfo,
}

#[derive(Clone, Debug)]
pub struct ReplaceAttachment {
    pub by: AttachmentMatch,
    pub original: String,
    pub file: String,
    pub info: AttachmentInfo,
}

#[derive(Clone, Debug)]
pub struct DeleteAttachment {
    pub by: AttachmentMatch,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct Attachments {
    pub add: Vec<AddAttachment>,
    pub replace: Vec<ReplaceAttachment>,
    pub delete: Vec<DeleteAttachment>,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub file: PathBuf,
    pub args: Vec<String>,
}

pub fn path_without_ext(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    match (s.rfind('.'), s.rfind(['/', '\\'])) {
        (Some(dot), Some(sep)) if dot > sep => s[..dot].to_string(),
        (Some(dot), None) => s[..dot].to_string(),
        _ => s,
    }
}

/// File name without folder or extension (handles both / and \\ separators).
pub fn file_stem(p: &Path) -> String {
    let s = p.to_string_lossy();
    let name = s.rsplit(['/', '\\']).next().unwrap_or("");
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[..dot].to_string(),
        _ => name.to_string(),
    }
}

pub fn pad_number(pad: u32, n: u32) -> String {
    format!("{:0width$}", n, width = pad as usize)
}

/// Split user-typed extra parameters into arguments, honouring "double" and 'single' quotes.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                in_token = true;
            }
            None if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            None => {
                cur.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        out.push(cur);
    }
    out
}

/// Quote one argument for display as a Windows command line.
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.chars().any(|c| c.is_whitespace() || c == '"' || c == '&' || c == '|') {
        return a.to_string();
    }
    format!("\"{}\"", a.replace('"', "\\\""))
}

pub fn display_command(exe: &str, job: &Job) -> String {
    let mut s = quote_arg(exe);
    s.push(' ');
    s.push_str(&quote_arg(&job.file.to_string_lossy()));
    for a in &job.args {
        s.push(' ');
        s.push_str(&quote_arg(a));
    }
    s
}

fn info_args(info: &AttachmentInfo, out: &mut Vec<String>) {
    if !info.name.is_empty() {
        out.push("--attachment-name".into());
        out.push(info.name.clone());
    }
    if !info.description.is_empty() {
        out.push("--attachment-description".into());
        out.push(info.description.clone());
    }
    if !info.mime.is_empty() {
        out.push("--attachment-mime-type".into());
        out.push(info.mime.clone());
    }
}

fn match_spec(by: AttachmentMatch, value: &str) -> String {
    match by {
        AttachmentMatch::Name => format!("name:{value}"),
        AttachmentMatch::Id => value.to_string(),
        AttachmentMatch::MimeType => format!("mime-type:{value}"),
    }
}

pub fn attachment_args(att: &Attachments) -> Vec<String> {
    let mut out = Vec::new();
    for d in &att.delete {
        out.push("--delete-attachment".into());
        out.push(match_spec(d.by, &d.value));
    }
    for a in &att.add {
        info_args(&a.info, &mut out);
        out.push("--add-attachment".into());
        out.push(a.file.clone());
    }
    for r in &att.replace {
        info_args(&r.info, &mut out);
        out.push("--replace-attachment".into());
        out.push(format!("{}:{}", match_spec(r.by, &r.original), r.file));
    }
    out
}


/* ------------------------------------------------------------------ rules */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NameCond {
    Anything,
    Contains,
    DoesntContain,
}

/// "When the track's language is X and its name contains Y, change it like this".
#[derive(Clone, Debug)]
pub struct Rule {
    /// None = any language
    pub language: Option<usize>,
    pub name_cond: NameCond,
    pub name_text: String,
    /// the changes (its `edit` switch is ignored)
    pub track: Track,
}

impl Rule {
    pub fn new(und: usize) -> Self {
        let mut track = Track::new(und);
        track.edit = true;
        Rule { language: None, name_cond: NameCond::Anything, name_text: String::new(), track }
    }

    /// Does a track with this language code and name match?
    pub fn matches(&self, code: &str, name: &str, lang_code: &dyn Fn(usize) -> String) -> bool {
        if let Some(l) = self.language {
            let want = lang_code(l);
            if !same_language(&want, code) {
                return false;
            }
        }
        let has = !self.name_text.trim().is_empty() && name.to_lowercase().contains(&self.name_text.trim().to_lowercase());
        match self.name_cond {
            NameCond::Anything => true,
            NameCond::Contains => has,
            NameCond::DoesntContain => !has,
        }
    }
}

/// ISO 639-2 /B and /T codes name the same language ("ger" / "deu").
pub fn same_language(a: &str, b: &str) -> bool {
    a == b || crate::mp4::to_terminology(a) == crate::mp4::to_terminology(b)
}

/// Settings of one track page (video, audio or subtitles).
#[derive(Clone, Debug)]
pub struct KindChanges {
    /// false: Track 1, 2, ... by position; true: rules by language / name
    pub use_rules: bool,
    pub tracks: Vec<Track>,
    pub rules: Vec<Rule>,
    /// when a track is made default, the others of this type stop being default
    pub only_one_default: bool,
}

impl KindChanges {
    pub fn new(und: usize) -> Self {
        Self { use_rules: false, tracks: vec![Track::new(und)], rules: Vec::new(), only_one_default: false }
    }

    pub fn change_count(&self) -> usize {
        if self.use_rules {
            self.rules.iter().map(|r| {
                let mut t = r.track.clone();
                t.edit = true;
                t.change_count()
            }).sum()
        } else {
            self.tracks.iter().map(|t| t.change_count()).sum()
        }
    }
}

/* ------------------------------------------------------------ tags, cover */

/// Show details for Plex / Jellyfin / Apple TV. Empty text = from the file name
/// (show, year) or leave unchanged (genre, description).
#[derive(Clone, Debug, Default)]
pub struct MetaTags {
    pub set: bool,
    pub show: String,
    pub year: String,
    pub genre: String,
    pub description: String,
    /// read season / episode from the file name
    pub season_episode: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverMode {
    FromFolder,
    OneImage,
}

#[derive(Clone, Debug)]
pub struct Cover {
    pub set: bool,
    pub mode: CoverMode,
    pub image: String,
}

impl Default for Cover {
    fn default() -> Self {
        Cover { set: false, mode: CoverMode::FromFolder, image: String::new() }
    }
}

/// Every change the user has set up: what Process files will do.
#[derive(Clone, Debug)]
pub struct Changes {
    pub general: General,
    pub meta: MetaTags,
    pub cover: Cover,
    pub kinds: [KindChanges; 3],
    pub att: Attachments,
}

impl Changes {
    pub fn new(und: usize) -> Self {
        Self {
            general: General::default(),
            meta: MetaTags { season_episode: true, ..Default::default() },
            cover: Cover::default(),
            kinds: [KindChanges::new(und), KindChanges::new(und), KindChanges::new(und)],
            att: Attachments::default(),
        }
    }

    pub fn general_count(&self) -> usize {
        let g = &self.general;
        usize::from(g.set_title)
            + usize::from(g.chapters.set)
            + usize::from(g.tags.set)
            + usize::from(g.set_extra && !g.extra.trim().is_empty())
            + usize::from(self.meta.set)
            + usize::from(self.cover.set)
    }

    pub fn attachment_count(&self) -> usize {
        self.att.add.len() + self.att.replace.len() + self.att.delete.len()
    }

    pub fn count(&self) -> usize {
        self.general_count() + self.kinds.iter().map(|k| k.change_count()).sum::<usize>() + self.attachment_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        assert_eq!(split_args(r#"--set "title=a b" -v 'x y'"#), vec!["--set", "title=a b", "-v", "x y"]);
        assert_eq!(split_args("  "), Vec::<String>::new());
        assert_eq!(split_args(r#"--chapters """#), vec!["--chapters", ""]);
    }

    #[test]
    fn display() {
        let job = Job { file: PathBuf::from(r"C:\My Videos\a.mkv"), args: vec!["--set".into(), "title=".into()] };
        assert_eq!(display_command("mkvpropedit", &job), r#"mkvpropedit "C:\My Videos\a.mkv" --set title="#);
    }
}
