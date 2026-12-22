//! Undo history. Before a batch changes any file, what's needed to put it back
//! is saved under %LOCALAPPDATA%\Flash Metadata Editor\Backups\<batch>\:
//! for MP4 / MOV the exact bytes that get overwritten, for MKV the old title,
//! track names / languages / flags, and copies of any chapters, tags and
//! attachments that will be replaced. Only properties are kept, never the video.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::json::{self, Value};
use crate::model::Format;
use crate::probe::Attachment;

/// JSON string literal.
pub fn q(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn q_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| q(s)).collect::<Vec<_>>().join(","))
}

pub fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).unwrap_or(&[]).iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()
}

/// File times as nanoseconds since 1970 (text, so no precision is lost).
pub fn time_to_text(t: Option<SystemTime>) -> String {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos().to_string()).unwrap_or_default()
}

pub fn text_to_time(s: &str) -> Option<SystemTime> {
    let n: u128 = s.trim().parse().ok()?;
    Some(UNIX_EPOCH + Duration::new((n / 1_000_000_000) as u64, (n % 1_000_000_000) as u32))
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileRecord {
    pub path: PathBuf,
    pub format: Format,
    /// this file's backup data: "f3" (folder for MKV, f3.restore for MP4)
    pub data: String,
    pub ok: bool,
    /// mkvpropedit arguments that undo the edit; {backup} = the data folder
    pub undo_args: Vec<String>,
    /// MKV attachments before the edit, with the saved copy's file name (if saved)
    pub attachments_before: Option<Vec<(Attachment, Option<String>)>>,
    /// false when part of the change can't be undone (extra parameters)
    pub complete: bool,
    pub before_modified: String,
    pub after_len: u64,
    pub after_modified: String,
    pub undone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub id: String,
    pub time: u64,
    pub summary: String,
    pub changes: usize,
    pub warnings: usize,
    pub errors: usize,
    pub files: Vec<FileRecord>,
    pub undone: bool,
}

pub fn root() -> PathBuf {
    crate::winutil::data_dir().join("Backups")
}

impl Batch {
    pub fn new(summary: String, changes: usize) -> Self {
        let time = crate::winutil::now_secs();
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_millis()).unwrap_or(0);
        let (y, mo, d, h, mi) = crate::winutil::local_time(time);
        let id = format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{:02}-{nanos:03}", time % 60);
        Batch { id, time, summary, changes, warnings: 0, errors: 0, files: Vec::new(), undone: false }
    }

    pub fn dir(&self) -> PathBuf {
        root().join(&self.id)
    }

    pub fn to_json(&self) -> String {
        let files: Vec<String> = self
            .files
            .iter()
            .map(|f| {
                let atts = match &f.attachments_before {
                    None => "null".to_string(),
                    Some(list) => format!(
                        "[{}]",
                        list.iter()
                            .map(|(a, saved)| format!(
                                "{{\"id\":{},\"name\":{},\"mime\":{},\"description\":{},\"saved\":{}}}",
                                a.id,
                                q(&a.name),
                                q(&a.mime),
                                q(&a.description),
                                saved.as_deref().map(q).unwrap_or_else(|| "null".into())
                            ))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                };
                format!(
                    "{{\"path\":{},\"format\":{},\"data\":{},\"ok\":{},\"undo_args\":{},\"attachments_before\":{},\"complete\":{},\"before_modified\":{},\"after_len\":{},\"after_modified\":{},\"undone\":{}}}",
                    q(&f.path.to_string_lossy()),
                    q(if f.format == Format::Mp4 { "mp4" } else { "mkv" }),
                    q(&f.data),
                    f.ok,
                    q_list(&f.undo_args),
                    atts,
                    f.complete,
                    q(&f.before_modified),
                    f.after_len,
                    q(&f.after_modified),
                    f.undone
                )
            })
            .collect();
        format!(
            "{{\"version\":1,\"id\":{},\"time\":{},\"summary\":{},\"changes\":{},\"warnings\":{},\"errors\":{},\"undone\":{},\"files\":[\n{}\n]}}\n",
            q(&self.id),
            self.time,
            q(&self.summary),
            self.changes,
            self.warnings,
            self.errors,
            self.undone,
            files.join(",\n")
        )
    }

    pub fn from_json(text: &str) -> Option<Batch> {
        let v = json::parse(text).ok()?;
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        let b = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let files = v
            .get("files")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|f| FileRecord {
                path: PathBuf::from(s(f, "path")),
                format: if s(f, "format") == "mp4" { Format::Mp4 } else { Format::Matroska },
                data: s(f, "data"),
                ok: b(f, "ok"),
                undo_args: str_list(f.get("undo_args")),
                attachments_before: f.get("attachments_before").and_then(Value::as_array).map(|list| {
                    list.iter()
                        .map(|a| {
                            (
                                Attachment { id: n(a, "id"), name: s(a, "name"), mime: s(a, "mime"), description: s(a, "description") },
                                a.get("saved").and_then(Value::as_str).map(|x| x.to_string()),
                            )
                        })
                        .collect()
                }),
                complete: b(f, "complete"),
                before_modified: s(f, "before_modified"),
                after_len: n(f, "after_len"),
                after_modified: s(f, "after_modified"),
                undone: b(f, "undone"),
            })
            .collect();
        Some(Batch {
            id: s(&v, "id"),
            time: n(&v, "time"),
            summary: s(&v, "summary"),
            changes: n(&v, "changes") as usize,
            warnings: n(&v, "warnings") as usize,
            errors: n(&v, "errors") as usize,
            files,
            undone: b(&v, "undone"),
        })
    }

    pub fn save(&self) -> Result<(), String> {
        std::fs::create_dir_all(self.dir()).map_err(|e| e.to_string())?;
        let tmp = self.dir().join("batch.json.tmp");
        std::fs::write(&tmp, self.to_json()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.dir().join("batch.json")).map_err(|e| e.to_string())
    }

    /// Can anything in this batch still be undone?
    pub fn undoable(&self) -> bool {
        !self.undone && self.files.iter().any(|f| f.ok && !f.undone)
    }
}

/// Most recent first.
pub fn list(limit: usize) -> Vec<Batch> {
    let Ok(rd) = std::fs::read_dir(root()) else { return Vec::new() };
    let mut out: Vec<Batch> = rd
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("batch.json")).ok())
        .filter_map(|t| Batch::from_json(&t))
        .collect();
    out.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
    out.truncate(limit);
    out
}

/// Save a file and wait until it's really on the disk.
pub fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// A note kept while an MP4 / MOV is being written: which file, and what it takes to recognise
/// it. Still there when the app starts = the edit was cut off (power cut, crash).
fn unfinished_file(dir: &Path, data: &str) -> PathBuf {
    dir.join(format!("{data}.unfinished"))
}

/// Save the undo data and the note, before the video itself is touched.
pub fn begin_mp4(dir: &Path, data: &str, video: &Path, r: &crate::mp4::Restore, longest: u64) -> Result<(), String> {
    let samples = crate::mp4::samples(video, r)?;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let list: Vec<String> = samples.iter().map(|(off, b)| format!("{{\"at\":{off},\"bytes\":{}}}", q(&hex(b)))).collect();
    let modified = std::fs::metadata(video).and_then(|m| m.modified()).ok();
    let note = format!(
        "{{\"path\":{},\"longest\":{longest},\"modified\":{},\"samples\":[{}]}}",
        q(&video.to_string_lossy()),
        q(&time_to_text(modified)),
        list.join(",")
    );
    write_synced(&dir.join(format!("{data}.restore")), &r.to_bytes())
        .and_then(|_| write_synced(&unfinished_file(dir, data), note.as_bytes()))
        .map_err(|e| format!("Couldn't save the undo backup ({e}), so the file was left unchanged"))
}

/// The video is complete again (edited, or put back).
pub fn end_mp4(dir: &Path, data: &str) {
    let _ = std::fs::remove_file(unfinished_file(dir, data));
}

/// Put back videos whose edit was cut off last time. Returns the ones that were.
pub fn recover() -> Vec<PathBuf> {
    recover_in(&root())
}

fn recover_in(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for batch in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for e in std::fs::read_dir(batch.path()).into_iter().flatten().flatten() {
            let note = e.path();
            if note.extension().is_none_or(|x| x != "unfinished") {
                continue;
            }
            let Some(v) = std::fs::read_to_string(&note).ok().and_then(|t| json::parse(&t).ok()) else {
                let _ = std::fs::remove_file(&note); // cut off while the note was written: the video wasn't touched yet
                continue;
            };
            let video = PathBuf::from(v.get("path").and_then(Value::as_str).unwrap_or(""));
            if !video.is_file() {
                continue; // its drive may not be connected: try again next time
            }
            let longest = v.get("longest").and_then(Value::as_u64).unwrap_or(0);
            let samples: Vec<(u64, Vec<u8>)> = v
                .get("samples")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|s| {
                    let hex = s.get("bytes").and_then(Value::as_str)?;
                    let bytes = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?;
                    Some((s.get("at").and_then(Value::as_u64)?, bytes))
                })
                .collect();
            let restore = std::fs::read(note.with_extension("restore")).ok().and_then(|b| crate::mp4::Restore::from_bytes(&b));
            let ours = restore.as_ref().is_some_and(|r| crate::mp4::same_file(&video, r, longest, &samples));
            if let (Some(r), true) = (restore, ours) {
                if crate::mp4::undo(&video, &r).is_err() {
                    continue; // in use or read-only right now: try again next time
                }
                set_modified(&video, v.get("modified").and_then(Value::as_str).and_then(text_to_time));
                out.push(video);
            }
            let _ = std::fs::remove_file(&note);
        }
    }
    out
}

/// Remove batches older than `days` (0 = keep forever).
pub fn clean_up(days: u32) {
    if days == 0 {
        return;
    }
    let cutoff = crate::winutil::now_secs().saturating_sub(days as u64 * 86_400);
    let Ok(rd) = std::fs::read_dir(root()) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let old = match std::fs::read_to_string(p.join("batch.json")).ok().and_then(|t| Batch::from_json(&t)) {
            Some(b) => b.time < cutoff,
            None => e.metadata().and_then(|m| m.modified()).map(|m| m < UNIX_EPOCH + Duration::from_secs(cutoff)).unwrap_or(false),
        };
        if old && p.starts_with(root()) {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

pub fn set_modified(p: &Path, t: Option<SystemTime>) {
    if let Some(t) = t {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(p) {
            let _ = f.set_modified(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_edit_is_put_back_at_the_next_start() {
        let root = std::env::temp_dir().join(format!("fme-recover-{}", std::process::id()));
        let dir = root.join("batch");
        std::fs::create_dir_all(&dir).unwrap();
        let video = root.join("A \"film\".mp4");
        let orig: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&video, &orig).unwrap();
        let r = crate::mp4::Restore { original_len: 5000, patches: vec![(100, orig[100..400].to_vec())] };
        begin_mp4(&dir, "f0", &video, &r, 5600).unwrap();
        let mut half = orig.clone();
        half[100..250].fill(0xEE);
        half.extend_from_slice(&[1; 300]);
        std::fs::write(&video, &half).unwrap();
        assert_eq!(recover_in(&root), vec![video.clone()]);
        assert_eq!(std::fs::read(&video).unwrap(), orig);
        assert!(recover_in(&root).is_empty());
        // finished normally: left alone
        begin_mp4(&dir, "f1", &video, &r, 5600).unwrap();
        std::fs::write(&video, &half).unwrap();
        end_mp4(&dir, "f1");
        assert!(recover_in(&root).is_empty());
        assert_eq!(std::fs::read(&video).unwrap(), half);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn json_roundtrip() {
        let mut b = Batch::new("6 files · title, \"tags\"".into(), 17);
        b.files.push(FileRecord {
            path: PathBuf::from(r#"C:\TV\a"b.mkv"#),
            format: Format::Matroska,
            data: "f0".into(),
            ok: true,
            undo_args: vec!["--edit".into(), "info".into(), "--set".into(), "title=Old \\ one".into()],
            attachments_before: Some(vec![(
                Attachment { id: 3, name: "cover.jpg".into(), mime: "image/jpeg".into(), description: String::new() },
                Some("att-3".into()),
            )]),
            complete: true,
            before_modified: "1700000000123456700".into(),
            after_len: 99,
            after_modified: "1700000001000000000".into(),
            undone: false,
        });
        let back = Batch::from_json(&b.to_json()).unwrap();
        assert_eq!(back, b);
        let t = text_to_time(&b.files[0].before_modified).unwrap();
        assert_eq!(time_to_text(Some(t)), "1700000000123456700");
    }
}
