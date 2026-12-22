//! Reads the current title, tracks, tags and attachments of a file: Matroska
//! with `mkvmerge -J` (MKVToolNix), MP4 / MOV directly. Several files are read
//! at once on background threads, and results are remembered until a file changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::SystemTime;

use crate::json::{self, Value};
use crate::model::{Format, TrackKind};
use crate::mp4;

/// How many files are read at the same time.
const READERS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    pub kind: TrackKind,
    pub codec: String,
    /// ISO 639-2 code as reported by mkvmerge, e.g. "eng"
    pub language: String,
    pub name: String,
    pub default: bool,
    pub forced: bool,
    pub enabled: bool,
    pub channels: Option<u64>,
    pub dimensions: String,
    /// Matroska: the track number (for mkvpropedit's track:@N). MP4: position among all tracks.
    pub number: u64,
}

impl TrackInfo {
    /// e.g. "AAC 5.1", "H.264 1920x1080", "SRT"
    pub fn format(&self) -> String {
        let codec = short_codec(&self.codec);
        match self.kind {
            TrackKind::Audio => match self.channels {
                Some(c) => format!("{codec} {}", channel_layout(c)),
                None => codec,
            },
            TrackKind::Video if !self.dimensions.is_empty() => format!("{codec} {}", self.dimensions),
            _ => codec,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileInfo {
    pub format: Format,
    pub title: String,
    pub tracks: Vec<TrackInfo>,
    /// MP4 only (Matroska tags aren't read)
    pub tags: Option<mp4::Tags>,
    pub has_cover: bool,
    pub attachments: Vec<Attachment>,
    pub has_chapters: bool,
    pub has_global_tags: bool,
    pub has_track_tags: bool,
}

impl Default for FileInfo {
    fn default() -> Self {
        FileInfo {
            format: Format::Matroska,
            title: String::new(),
            tracks: Vec::new(),
            tags: None,
            has_cover: false,
            attachments: Vec::new(),
            has_chapters: false,
            has_global_tags: false,
            has_track_tags: false,
        }
    }
}

impl FileInfo {
    pub fn of_kind(&self, kind: TrackKind) -> Vec<&TrackInfo> {
        self.tracks.iter().filter(|t| t.kind == kind).collect()
    }

    /// What has to match between files for track N to mean the same thing.
    pub fn layout(&self, kind: TrackKind) -> Vec<String> {
        self.of_kind(kind).iter().map(|t| t.language.clone()).collect()
    }

    pub fn same_layout(&self, other: &FileInfo) -> bool {
        [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle].iter().all(|k| self.layout(*k) == other.layout(*k))
    }
}

pub fn short_codec(c: &str) -> String {
    let map: &[(&str, &str)] = &[
        ("AVC/H.264", "H.264"),
        ("HEVC/H.265", "HEVC"),
        ("AV1", "AV1"),
        ("VP9", "VP9"),
        ("MPEG-H", "HEVC"),
        ("E-AC-3", "E-AC-3"),
        ("AC-3", "AC-3"),
        ("TrueHD", "TrueHD"),
        ("DTS-HD Master Audio", "DTS-HD MA"),
        ("DTS", "DTS"),
        ("FLAC", "FLAC"),
        ("Opus", "Opus"),
        ("Vorbis", "Vorbis"),
        ("AAC", "AAC"),
        ("MP3", "MP3"),
        ("PCM", "PCM"),
        ("SubRip/SRT", "SRT"),
        ("SubStationAlpha", "ASS"),
        ("HDMV PGS", "PGS"),
        ("VobSub", "VobSub"),
        ("WebVTT", "WebVTT"),
    ];
    map.iter().find(|(k, _)| c.starts_with(k)).map(|(_, v)| v.to_string()).unwrap_or_else(|| c.to_string())
}

fn channel_layout(c: u64) -> String {
    match c {
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n}ch"),
    }
}

/// Parse `mkvmerge -J` output.
pub fn parse(text: &str) -> Result<FileInfo, String> {
    let v = json::parse(text)?;
    if let Some(errs) = v.get("errors").and_then(Value::as_array) {
        if let Some(e) = errs.first().and_then(Value::as_str) {
            return Err(e.trim().to_string());
        }
    }
    let recognized = v.get("container").and_then(|c| c.get("recognized")).and_then(Value::as_bool);
    if recognized == Some(false) {
        return Err("Not a recognised media file".into());
    }
    let mut info = FileInfo::default();
    for t in v.get("tracks").and_then(Value::as_array).unwrap_or(&[]) {
        let kind = match t.get("type").and_then(Value::as_str) {
            Some("video") => TrackKind::Video,
            Some("audio") => TrackKind::Audio,
            Some("subtitles") => TrackKind::Subtitle,
            _ => continue,
        };
        let props = t.get("properties");
        let p_str = |k: &str| props.and_then(|p| p.get(k)).and_then(Value::as_str).unwrap_or("").to_string();
        let p_bool = |k: &str, d: bool| props.and_then(|p| p.get(k)).and_then(Value::as_bool).unwrap_or(d);
        let mut language = p_str("language");
        if language.is_empty() {
            language = "und".into();
        }
        info.tracks.push(TrackInfo {
            number: props.and_then(|p| p.get("number")).and_then(Value::as_u64).unwrap_or(0),
            kind,
            codec: t.get("codec").and_then(Value::as_str).unwrap_or("").to_string(),
            language,
            name: p_str("track_name"),
            default: p_bool("default_track", true),
            forced: p_bool("forced_track", false),
            enabled: p_bool("enabled_track", true),
            channels: props.and_then(|p| p.get("audio_channels")).and_then(Value::as_u64),
            dimensions: p_str("pixel_dimensions"),
        });
    }
    info.title = v
        .get("container")
        .and_then(|c| c.get("properties"))
        .and_then(|p| p.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    for a in v.get("attachments").and_then(Value::as_array).unwrap_or(&[]) {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let att = Attachment {
            id: a.get("id").and_then(Value::as_u64).unwrap_or(0),
            name: s("file_name"),
            mime: s("content_type"),
            description: s("description"),
        };
        if is_cover_name(&att.name) {
            info.has_cover = true;
        }
        info.attachments.push(att);
    }
    let count = |k: &str| {
        v.get(k)
            .and_then(Value::as_array)
            .map(|a| a.iter().any(|e| e.get("num_entries").and_then(Value::as_u64).unwrap_or(1) > 0))
            .unwrap_or(false)
    };
    info.has_chapters = count("chapters");
    info.has_global_tags = count("global_tags");
    info.has_track_tags = count("track_tags");
    Ok(info)
}

/// Matroska cover art is an attachment named cover.jpg / cover.png (any case).
pub fn is_cover_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.starts_with("cover.") || l.starts_with("cover_land.")
}

fn from_mp4(m: mp4::Mp4Info) -> FileInfo {
    FileInfo {
        format: Format::Mp4,
        title: m.title,
        tracks: m
            .tracks
            .into_iter()
            .map(|t| TrackInfo {
                kind: t.kind,
                codec: t.codec,
                language: t.language,
                name: t.name,
                // MP4 has no separate default flag: players treat "enabled" as default
                default: t.enabled,
                forced: false,
                enabled: t.enabled,
                channels: t.channels,
                dimensions: t.dimensions,
                number: t.index as u64,
            })
            .collect(),
        tags: Some(m.tags),
        has_cover: m.has_cover,
        attachments: Vec::new(),
        has_chapters: false,
        has_global_tags: false,
        has_track_tags: false,
    }
}

pub fn probe(mkvmerge: &str, file: &Path) -> Result<FileInfo, String> {
    if Format::of(file) == Some(Format::Mp4) {
        return mp4::probe(file).map(from_mp4);
    }
    let mut cmd = Command::new(mkvmerge);
    cmd.arg("-J").arg(file).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::winutil::no_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("Couldn't run mkvmerge ({e}). Check MKVToolNix in Settings."))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "mkvmerge returned nothing".into() } else { err });
    }
    parse(&text)
}

/// Size and modified time: if either changes, the file is read again.
pub type Stamp = (u64, Option<SystemTime>);

pub fn stamp(p: &Path) -> Stamp {
    match std::fs::metadata(p) {
        Ok(m) => (m.len(), m.modified().ok()),
        Err(_) => (0, None),
    }
}

/// Background workers that read several files at once.
pub struct Prober {
    tx: Sender<(String, PathBuf)>,
    pub rx: Receiver<(PathBuf, Stamp, Result<FileInfo, String>)>,
    cache: HashMap<PathBuf, (Stamp, FileInfo)>,
}

impl Prober {
    pub fn start(repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, jobs) = channel::<(String, PathBuf)>();
        let jobs = Arc::new(Mutex::new(jobs));
        let (done, rx) = channel();
        let repaint = Arc::new(repaint);
        for _ in 0..READERS {
            let jobs = jobs.clone();
            let done = done.clone();
            let repaint = repaint.clone();
            thread::spawn(move || loop {
                let next = jobs.lock().ok().and_then(|j| j.recv().ok());
                let Some((exe, path)) = next else { break };
                let st = stamp(&path);
                let r = probe(&exe, &path);
                if done.send((path, st, r)).is_err() {
                    break;
                }
                repaint();
            });
        }
        Self { tx, rx, cache: HashMap::new() }
    }

    /// Already read and unchanged since? Then no need to read it again.
    pub fn cached(&self, file: &Path) -> Option<FileInfo> {
        let (st, info) = self.cache.get(file)?;
        (*st == stamp(file)).then(|| info.clone())
    }

    pub fn remember(&mut self, file: &Path, st: Stamp, info: &FileInfo) {
        self.cache.insert(file.to_path_buf(), (st, info.clone()));
    }

    pub fn forget(&mut self, file: &Path) {
        self.cache.remove(file);
    }

    pub fn request(&self, mkvmerge: &str, file: PathBuf) {
        let _ = self.tx.send((mkvmerge.to_string(), file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
  "attachments": [],
  "chapters": [{"num_entries": 6}],
  "container": {"properties": {"duration": 2593000000000}, "recognized": true, "supported": true, "type": "Matroska"},
  "errors": [],
  "file_name": "S01E01.mkv",
  "global_tags": [],
  "identification_format_version": 18,
  "track_tags": [],
  "tracks": [
    {"codec": "HEVC/H.265/MPEG-H", "id": 0, "properties": {"codec_id": "V_MPEGH/ISO/HEVC", "default_track": true, "enabled_track": true, "forced_track": false, "language": "und", "number": 1, "pixel_dimensions": "1920x1080"}, "type": "video"},
    {"codec": "E-AC-3", "id": 1, "properties": {"audio_channels": 6, "default_track": true, "enabled_track": true, "forced_track": false, "language": "eng", "language_ietf": "en", "track_name": "English 5.1"}, "type": "audio"},
    {"codec": "AAC", "id": 2, "properties": {"audio_channels": 2, "default_track": false, "forced_track": false, "language": "jpn"}, "type": "audio"},
    {"codec": "SubRip/SRT", "id": 3, "properties": {"default_track": false, "forced_track": true, "language": "eng", "track_name": "Signs & Songs"}, "type": "subtitles"},
    {"codec": "Something", "id": 4, "properties": {}, "type": "buttons"}
  ],
  "warnings": []
}"#;

    #[test]
    fn parses_mkvmerge() {
        let info = parse(SAMPLE).unwrap();
        assert_eq!(info.tracks.len(), 4);
        let audio = info.of_kind(TrackKind::Audio);
        assert_eq!(audio.len(), 2);
        assert_eq!(audio[0].language, "eng");
        assert_eq!(audio[0].name, "English 5.1");
        assert_eq!(audio[0].format(), "E-AC-3 5.1");
        assert_eq!(audio[1].format(), "AAC stereo");
        assert!(!audio[1].default);
        let subs = info.of_kind(TrackKind::Subtitle);
        assert!(subs[0].forced);
        assert_eq!(subs[0].name, "Signs & Songs");
        assert_eq!(info.of_kind(TrackKind::Video)[0].format(), "HEVC 1920x1080");
        assert_eq!(info.layout(TrackKind::Audio), vec!["eng", "jpn"]);
    }

    #[test]
    fn errors() {
        let bad = r#"{"container": {"recognized": false, "supported": false}, "errors": ["The file 'x.txt' could not be opened for reading."], "tracks": []}"#;
        assert!(parse(bad).unwrap_err().contains("could not be opened"));
    }
}
