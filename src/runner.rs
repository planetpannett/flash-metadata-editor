//! Processes files on background threads, several at once. For each file the
//! undo backup is made first, then the change is written (mkvpropedit for
//! Matroska, directly for MP4 / MOV). Cancelling lets files that are already
//! being written finish (stopping mid-write could damage them) and starts no more.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::backup::{self, FileRecord};
use crate::model::{display_command, quote_arg, Format, Job};
use crate::mp4;
use crate::plan::{FilePlan, Op};
use crate::probe;
use crate::tools::Tools;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogKind {
    Info,
    File,
    Command,
    Normal,
    Warning,
    Error,
    Success,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ok,
    Warnings,
    Failed,
    Skipped,
}

pub enum Task {
    /// Make the planned change. `data` is this file's backup name ("f3").
    Edit { plan: FilePlan, data: String },
    /// Put a file back. `dir` is the batch's backup folder.
    Undo { record: FileRecord, dir: PathBuf },
}

pub struct Outcome {
    pub status: Status,
    pub log: Vec<(LogKind, String)>,
    pub record: Option<FileRecord>,
}

#[allow(dead_code)]
pub enum Msg {
    Started { index: usize },
    Done { index: usize, file: PathBuf, outcome: Outcome },
    Finished { cancelled: bool },
}

#[derive(Clone)]
pub struct Options {
    pub tools: Tools,
    pub keep_dates: bool,
    pub backup_dir: PathBuf,
}

pub struct Runner {
    pub rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

impl Runner {
    pub fn start(tasks: Vec<Task>, workers: usize, opts: Options, repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx) = channel();
        let total = tasks.len();
        let _ = total;
        let cancel = Arc::new(AtomicBool::new(false));
        let queue: Arc<Mutex<std::vec::IntoIter<(usize, Task)>>> =
            Arc::new(Mutex::new(tasks.into_iter().enumerate().collect::<Vec<_>>().into_iter()));
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
        let workers = workers.clamp(1, 8).min(total.max(1));
        let left = Arc::new(Mutex::new(workers));
        for _ in 0..workers {
            let (tx, cancel, queue, repaint, opts, left) =
                (tx.clone(), cancel.clone(), queue.clone(), repaint.clone(), opts.clone(), left.clone());
            thread::spawn(move || {
                loop {
                    if cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    let next = queue.lock().ok().and_then(|mut q| q.next());
                    let Some((index, task)) = next else { break };
                    let _ = tx.send(Msg::Started { index });
                    repaint();
                    let (file, outcome) = match task {
                        Task::Edit { plan, data } => (plan.file.clone(), edit(&plan, &data, &opts)),
                        Task::Undo { record, dir } => (record.path.clone(), undo(&record, &dir, &opts)),
                    };
                    let _ = tx.send(Msg::Done { index, file, outcome });
                    repaint();
                }
                let last = left.lock().map(|mut n| {
                    *n -= 1;
                    *n == 0
                });
                if last.unwrap_or(false) {
                    let _ = tx.send(Msg::Finished { cancelled: cancel.load(Ordering::SeqCst) });
                    repaint();
                }
            });
        }
        Self { rx, cancel }
    }

    /// Start no more files; ones being written now are finished.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Run a tool, returning its exit code and output lines.
fn run(exe: &str, args: &[String]) -> (Option<i32>, Vec<String>) {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::winutil::no_window(&mut cmd);
    match cmd.output() {
        Err(e) => (None, vec![format!("Couldn't start {exe}: {e}. Check MKVToolNix in Settings.")]),
        Ok(o) => {
            let mut lines: Vec<String> = String::from_utf8_lossy(&o.stdout)
                .lines()
                .chain(String::from_utf8_lossy(&o.stderr).lines())
                .map(|l| l.trim_end().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            lines.retain(|l| !l.starts_with("The file is being analyzed") && !l.starts_with("Done."));
            (o.status.code(), lines)
        }
    }
}

fn classify(line: &str) -> LogKind {
    let l = line.to_ascii_lowercase();
    if l.starts_with("error") {
        LogKind::Error
    } else if l.starts_with("warning") {
        LogKind::Warning
    } else {
        LogKind::Normal
    }
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Read-only files are made writable for the edit, then set back to read-only.
fn with_writable(file: &Path, work: impl FnOnce() -> Outcome) -> Outcome {
    let read_only = std::fs::metadata(file).map(|m| m.permissions().readonly()).unwrap_or(false);
    if read_only {
        if let Err(e) = set_read_only(file, false) {
            let mut log = Vec::new();
            return failed(&mut log, format!("This file is read-only and couldn't be made writable ({e})"));
        }
    }
    let mut out = work();
    if read_only {
        let _ = set_read_only(file, true);
        out.log.insert(0, (LogKind::Info, "The file is read-only: it was made writable for the edit and set back to read-only afterwards".into()));
    }
    out
}

fn set_read_only(file: &Path, on: bool) -> std::io::Result<()> {
    let mut perm = std::fs::metadata(file)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(on);
    std::fs::set_permissions(file, perm)
}

fn failed(log: &mut Vec<(LogKind, String)>, msg: String) -> Outcome {
    log.push((LogKind::Error, msg));
    Outcome { status: Status::Failed, log: std::mem::take(log), record: None }
}

fn edit(plan: &FilePlan, data: &str, o: &Options) -> Outcome {
    with_writable(&plan.file, || edit_inner(plan, data, o))
}

fn edit_inner(plan: &FilePlan, data: &str, o: &Options) -> Outcome {
    let file = &plan.file;
    let mut log = Vec::new();
    let before = modified(file);
    let stamp_before = probe::stamp(file);
    let mut record = FileRecord {
        path: file.clone(),
        format: plan.format.unwrap_or(Format::Matroska),
        data: data.to_string(),
        ok: false,
        undo_args: Vec::new(),
        attachments_before: None,
        complete: true,
        before_modified: backup::time_to_text(before),
        after_len: 0,
        after_modified: String::new(),
        undone: false,
    };
    let mut status = Status::Ok;

    match &plan.op {
        Op::Nothing => return Outcome { status: Status::Skipped, log, record: None },
        Op::Mp4(op) => {
            let mut edit = op.edit.clone();
            if let Some(img) = &op.cover {
                match std::fs::read(img) {
                    Ok(bytes) => edit.cover = Some((bytes, crate::plan::is_png(img))),
                    Err(e) => return failed(&mut log, format!("Couldn't read the cover image {} ({e})", img.display())),
                }
            }
            if let Err(e) = std::fs::create_dir_all(&o.backup_dir) {
                return failed(&mut log, format!("Couldn't create the undo folder ({e}), so the file was left unchanged"));
            }
            // The undo data is on the disk before the video is touched, so even a power cut
            // part-way can be put right (see backup::recover).
            let done = mp4::apply(file, &edit, &mut |r, longest| backup::begin_mp4(&o.backup_dir, data, file, r, longest));
            if !done.as_ref().is_err_and(|e| e.contains(mp4::NOT_PUT_BACK)) {
                backup::end_mp4(&o.backup_dir, data);
            }
            match done {
                Err(e) => return failed(&mut log, e),
                Ok((_, placement)) => {
                    log.push((
                        LogKind::Info,
                        match placement {
                            mp4::Placement::InPlace => "Edited in place".to_string(),
                            mp4::Placement::MovedToEnd => "The new details didn't fit where the old ones were, so they were added at the end of the file (the video wasn't rewritten)".to_string(),
                        },
                    ));
                }
            }
        }
        Op::Mkv(op) => {
            let dir = o.backup_dir.join(data);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return failed(&mut log, format!("Couldn't create the undo folder ({e}), so the file was left unchanged"));
            }
            // 1) save what will be replaced
            let mut saves: Vec<String> = Vec::new();
            if op.save_chapters {
                saves.extend(["chapters".into(), dir.join("chapters.xml").to_string_lossy().to_string()]);
            }
            if op.save_tags {
                saves.extend(["tags".into(), dir.join("tags.xml").to_string_lossy().to_string()]);
            }
            if !op.save_attachments.is_empty() {
                saves.push("attachments".into());
                for a in &op.save_attachments {
                    saves.push(format!("{}:{}", a.id, dir.join(format!("att-{}", a.id)).to_string_lossy()));
                }
            }
            if !saves.is_empty() {
                let mut args = vec![file.to_string_lossy().to_string()];
                args.extend(saves);
                let (code, lines) = run(&o.tools.exe("mkvextract"), &args);
                if code != Some(0) && code != Some(1) {
                    log.extend(lines.into_iter().map(|l| (classify(&l), l)));
                    return failed(&mut log, "Couldn't save the current chapters / tags / attachments for undo, so the file was left unchanged".into());
                }
            }
            record.undo_args = op.undo_args.clone();
            record.complete = op.undo_complete;
            record.attachments_before = op.attachments_before.as_ref().map(|list| {
                list.iter()
                    .map(|a| {
                        let saved = op.save_attachments.iter().any(|s| s.id == a.id).then(|| format!("att-{}", a.id));
                        (a.clone(), saved)
                    })
                    .collect()
            });

            // 2) the edit
            let mut args = op.args.clone();
            if let Some(xml) = &op.tags_xml {
                let p = dir.join("new-tags.xml");
                if let Err(e) = std::fs::write(&p, xml) {
                    return failed(&mut log, format!("Couldn't write the tags file ({e})"));
                }
                for a in args.iter_mut() {
                    *a = a.replace("{tags_xml}", &p.to_string_lossy());
                }
            }
            let exe = o.tools.exe("mkvpropedit");
            log.push((LogKind::Command, display_command(&exe, &Job { file: file.clone(), args: args.clone() })));
            let mut full = vec![file.to_string_lossy().to_string()];
            full.extend(args);
            let (code, lines) = run(&exe, &full);
            log.extend(lines.into_iter().map(|l| (classify(&l), l)));
            match code {
                Some(0) => {}
                Some(1) => status = Status::Warnings,
                other => {
                    let why = match other {
                        Some(c) => format!("mkvpropedit failed (exit code {c})"),
                        None => "mkvpropedit didn't finish".into(),
                    };
                    // It may have changed some of the file before it failed: keep what undoes that.
                    if probe::stamp(file) == stamp_before {
                        return failed(&mut log, why);
                    }
                    if o.keep_dates {
                        backup::set_modified(file, before);
                    }
                    let st = probe::stamp(file);
                    record.ok = true;
                    record.after_len = st.0;
                    record.after_modified = backup::time_to_text(st.1);
                    let mut out = failed(&mut log, format!("{why}. Part of the file was changed: use Undo to put it back"));
                    out.record = Some(record);
                    return out;
                }
            }
            if !op.undo_complete {
                log.push((LogKind::Warning, "Extra parameters were used: those changes can't be undone".into()));
            }
        }
    }

    if o.keep_dates {
        backup::set_modified(file, before);
    }
    let st = probe::stamp(file);
    record.ok = true;
    record.after_len = st.0;
    record.after_modified = backup::time_to_text(st.1);
    log.push((if status == Status::Ok { LogKind::Success } else { LogKind::Warning }, if status == Status::Ok { "Done".into() } else { "Done, with warnings".into() }));
    Outcome { status, log, record: Some(record) }
}

fn undo(r: &FileRecord, dir: &Path, o: &Options) -> Outcome {
    with_writable(&r.path, || undo_inner(r, dir, o))
}

fn undo_inner(r: &FileRecord, dir: &Path, o: &Options) -> Outcome {
    let mut log = Vec::new();
    let file = &r.path;
    let now = probe::stamp(file);
    if !file.is_file() {
        return failed(&mut log, "The file isn't there any more".into());
    }
    if now.0 != r.after_len || backup::time_to_text(now.1) != r.after_modified {
        return failed(&mut log, "The file has changed since it was edited, so it was left as it is".into());
    }
    match r.format {
        Format::Mp4 => {
            let restore = std::fs::read(dir.join(format!("{}.restore", r.data))).ok().and_then(|b| mp4::Restore::from_bytes(&b));
            let Some(restore) = restore else {
                return failed(&mut log, "The undo backup for this file is missing".into());
            };
            if let Err(e) = mp4::undo(file, &restore) {
                return failed(&mut log, e);
            }
        }
        Format::Matroska => {
            let data = dir.join(&r.data);
            let mut args: Vec<String> =
                r.undo_args.iter().map(|a| a.replace("{backup}", &data.to_string_lossy())).collect();
            if let Some(before) = &r.attachments_before {
                let current = match probe::probe(&o.tools.exe("mkvmerge"), file) {
                    Ok(i) => i.attachments,
                    Err(e) => return failed(&mut log, format!("Couldn't read the file's attachments ({e})")),
                };
                let key = |a: &probe::Attachment| (a.name.clone(), a.mime.clone());
                // remove attachments the edit added
                let mut wanted: Vec<_> = before.iter().map(|(a, _)| key(a)).collect();
                for a in &current {
                    if let Some(p) = wanted.iter().position(|k| *k == key(a)) {
                        wanted.remove(p);
                    } else {
                        args.extend(["--delete-attachment".into(), a.id.to_string()]);
                    }
                }
                // put back the ones it removed
                let mut present: Vec<_> = current.iter().map(key).collect();
                for (a, saved) in before {
                    if let Some(p) = present.iter().position(|k| *k == key(a)) {
                        present.remove(p);
                        continue;
                    }
                    match saved {
                        Some(name) => {
                            args.extend(["--attachment-name".into(), a.name.clone(), "--attachment-mime-type".into(), a.mime.clone()]);
                            if !a.description.is_empty() {
                                args.extend(["--attachment-description".into(), a.description.clone()]);
                            }
                            args.extend(["--add-attachment".into(), data.join(name).to_string_lossy().to_string()]);
                        }
                        None => log.push((LogKind::Warning, format!("Attachment {} couldn't be put back (no copy was saved)", a.name))),
                    }
                }
            }
            if !args.is_empty() {
                let exe = o.tools.exe("mkvpropedit");
                log.push((LogKind::Command, format!("{} {} {}", quote_arg(&exe), quote_arg(&file.to_string_lossy()), args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" "))));
                let mut full = vec![file.to_string_lossy().to_string()];
                full.extend(args);
                let (code, lines) = run(&exe, &full);
                log.extend(lines.into_iter().map(|l| (classify(&l), l)));
                if code != Some(0) && code != Some(1) {
                    return failed(&mut log, "mkvpropedit couldn't undo the change".into());
                }
            }
            if !r.complete {
                log.push((LogKind::Warning, "Changes made with extra parameters can't be undone".into()));
            }
        }
    }
    if o.keep_dates {
        backup::set_modified(file, backup::text_to_time(&r.before_modified));
    }
    log.push((LogKind::Success, "Undone".into()));
    let mut rec = r.clone();
    rec.undone = true;
    Outcome { status: if r.complete { Status::Ok } else { Status::Warnings }, log, record: Some(rec) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Line, Mp4Op};

    fn opts(dir: &Path) -> Options {
        Options { tools: Tools { dir: None }, keep_dates: true, backup_dir: dir.to_path_buf() }
    }

    #[test]
    fn mp4_edit_and_undo_in_parallel() {
        // two copies of a small generated MP4, edited 2 at a time, then undone
        let src = std::path::PathBuf::from("/tmp/media/orig-fast.mp4");
        if !src.is_file() {
            return; // made by the test setup; skip elsewhere
        }
        let dir = std::env::temp_dir().join(format!("fme-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tasks = Vec::new();
        let mut files = Vec::new();
        for i in 0..3 {
            let f = dir.join(format!("v{i}.mp4"));
            std::fs::copy(&src, &f).unwrap();
            files.push(f.clone());
            let edit = mp4::Edit { title: Some(format!("Title {i}")), ..Default::default() };
            tasks.push(Task::Edit {
                plan: FilePlan {
                    file: f,
                    format: Some(Format::Mp4),
                    lines: vec![Line { what: "Title".into(), field: String::new(), before: String::new(), after: String::new() }],
                    notes: vec![],
                    error: None,
                    op: Op::Mp4(Mp4Op { edit, cover: None }),
                },
                data: format!("f{i}"),
            });
        }
        let before_mtime = modified(&files[0]);
        let r = Runner::start(tasks, 2, opts(&dir), || {});
        let mut records = Vec::new();
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, .. } => {
                    assert_eq!(outcome.status, Status::Ok);
                    records.push(outcome.record.unwrap());
                }
                Msg::Finished { cancelled } => {
                    assert!(!cancelled);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(records.len(), 3);
        assert_eq!(modified(&files[0]), before_mtime, "date modified kept");
        assert!(mp4::probe(&files[1]).unwrap().title.starts_with("Title"));

        let tasks: Vec<Task> = records.into_iter().map(|record| Task::Undo { record, dir: dir.clone() }).collect();
        let r = Runner::start(tasks, 4, opts(&dir), || {});
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, .. } => assert_eq!(outcome.status, Status::Ok, "{:?}", outcome.log),
                Msg::Finished { .. } => break,
                _ => {}
            }
        }
        for f in &files {
            assert_eq!(std::fs::read(f).unwrap(), std::fs::read(&src).unwrap());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod mkv_tests {
    use super::*;
    use crate::model::{Changes, CoverMode, NameCond, Rule};
    use crate::plan::{plan_all, Langs};

    fn summary(p: &Path) -> String {
        let i = probe::probe("mkvmerge", p).unwrap();
        let tracks: Vec<String> = i
            .tracks
            .iter()
            .map(|t| format!("{:?}/{}/{}/d{}/f{}/e{}", t.kind, t.language, t.name, t.default, t.forced, t.enabled))
            .collect();
        let atts: Vec<String> = i.attachments.iter().map(|a| format!("{}:{}", a.name, a.mime)).collect();
        format!("title={} | {} | att={} | ch={} | tags={}", i.title, tracks.join(", "), atts.join(","), i.has_chapters, i.has_global_tags)
    }

    #[test]
    fn mkv_edit_and_undo() {
        let src = PathBuf::from("/tmp/media/orig-The Expanse - S01E05 - Back to the Butcher.mkv");
        if !src.is_file() || !Path::new("/usr/bin/mkvpropedit").is_file() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fme-mkv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("The Expanse - S01E05 - Back to the Butcher.mkv");
        std::fs::copy(&src, &f).unwrap();
        std::fs::copy("/tmp/media/poster.jpg", dir.join("poster.jpg")).unwrap();
        let before = summary(&f);

        let codes = ["und", "eng", "jpn"];
        let names = ["Undetermined", "English", "Japanese"];
        let langs = Langs { codes: &codes, names: &names };
        let mut ch = Changes::new(0);
        ch.general.set_title = true;
        ch.general.title.text = "{show} - S{season}E{episode} - {episode_title}".into();
        ch.general.chapters.set = true; // remove
        let a = &mut ch.kinds[1];
        a.use_rules = true;
        a.only_one_default = true;
        let mut r = Rule::new(0);
        r.language = Some(1);
        r.name_cond = NameCond::DoesntContain;
        r.name_text = "comment".into();
        r.track.default.set = true;
        r.track.set_name = true;
        r.track.name.text = "English 2.0".into();
        a.rules.push(r);
        let s = &mut ch.kinds[2].tracks[0];
        s.edit = true;
        s.forced.set = true;
        s.set_language = true;
        s.language = 2;
        ch.meta.set = true;
        ch.meta.genre = "Sci-Fi".into();
        ch.cover.set = true;
        ch.cover.mode = CoverMode::FromFolder;
        ch.att.delete.push(crate::model::DeleteAttachment { by: crate::model::AttachmentMatch::Name, value: "poster.jpg".into() });

        let info = probe::probe("mkvmerge", &f).unwrap();
        let plans = plan_all(&[f.clone()], &|_| Some(Ok(info.clone())), &ch, &langs);
        eprintln!("LINES {:#?}\nNOTES {:?}", plans[0].lines, plans[0].notes);
        let opts = Options { tools: Tools { dir: Some(PathBuf::from("/usr/bin")) }, keep_dates: true, backup_dir: dir.join("backup") };
        let r = Runner::start(vec![Task::Edit { plan: plans[0].clone(), data: "f0".into() }], 1, opts.clone(), || {});
        let mut rec = None;
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, .. } => {
                    eprintln!("EDIT LOG {:#?}", outcome.log);
                    assert_eq!(outcome.status, Status::Ok);
                    rec = outcome.record;
                }
                Msg::Finished { .. } => break,
                _ => {}
            }
        }
        let after = summary(&f);
        eprintln!("BEFORE {before}\nAFTER  {after}");
        assert!(after.contains("title=The Expanse - S01E05 - Back to the Butcher"));
        assert!(after.contains("Audio/eng/Commentary/dfalse"));
        assert!(after.contains("Audio/eng/English 2.0/dtrue"));
        assert!(after.contains("Subtitle/jpn//dfalse/ftrue"));
        assert!(after.contains("att=cover.jpg:image/jpeg"));
        assert!(after.contains("ch=false"));
        assert!(after.contains("tags=true"));

        let r = Runner::start(vec![Task::Undo { record: rec.unwrap(), dir: dir.join("backup") }], 1, opts, || {});
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, .. } => {
                    eprintln!("UNDO LOG {:#?}", outcome.log);
                    assert_eq!(outcome.status, Status::Ok);
                }
                Msg::Finished { .. } => break,
                _ => {}
            }
        }
        let undone = summary(&f);
        eprintln!("UNDONE {undone}");
        assert_eq!(undone, before);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod stress {
    use super::*;
    use crate::model::{Changes, CoverMode, NameCond, Rule};
    use crate::plan::{plan_all, Langs};

    fn md5(p: &Path) -> Vec<u8> {
        std::fs::read(p).unwrap()
    }

    /// 60 mixed files, 4 at a time, then everything undone: every file must be
    /// byte-identical again (MP4/MOV) or have the same details (MKV).
    #[test]
    #[ignore]
    fn batch_of_sixty() {
        let dir = std::env::temp_dir().join(format!("fme-stress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy("/tmp/media/poster.jpg", dir.join("poster.jpg")).unwrap();
        let srcs = [
            ("/tmp/media/orig-fast.mp4", "mp4"),
            ("/tmp/media/orig-slow.mp4", "m4v"),
            ("/tmp/media/orig-mov.mov", "mov"),
            ("/tmp/media/orig-The Expanse - S01E05 - Back to the Butcher.mkv", "mkv"),
        ];
        let mut files = Vec::new();
        for i in 0..60 {
            let (src, ext) = srcs[i % 4];
            let f = dir.join(format!("Show Name - S02E{:02} - Episode {i}.{ext}", i + 1));
            std::fs::copy(src, &f).unwrap();
            files.push(f);
        }
        let originals: Vec<Vec<u8>> = files.iter().map(|f| md5(f)).collect();
        let before: Vec<_> = files.iter().map(|f| probe::probe("mkvmerge", f).unwrap()).collect();

        let codes = ["und", "eng", "jpn", "ger"];
        let names = ["Undetermined", "English", "Japanese", "German"];
        let langs = Langs { codes: &codes, names: &names };
        let mut ch = Changes::new(0);
        ch.general.set_title = true;
        ch.general.title.text = "{show} - S{season}E{episode} - {episode_title}".into();
        ch.meta.set = true;
        ch.meta.genre = "Drama".into();
        ch.cover.set = true;
        ch.cover.mode = CoverMode::FromFolder;
        let a = &mut ch.kinds[1];
        a.use_rules = true;
        a.only_one_default = true;
        let mut r = Rule::new(0);
        r.language = Some(1);
        r.name_cond = NameCond::DoesntContain;
        r.name_text = "commentary".into();
        r.track.default.set = true;
        r.track.set_language = true;
        r.track.language = 3;
        a.rules.push(r);
        let s = &mut ch.kinds[2].tracks[0];
        s.edit = true;
        s.forced.set = true;
        s.set_name = true;
        s.name.text = "Subs {num}".into();
        s.name.numbering = true;

        let infos = before.clone();
        let lookup = |p: &Path| files.iter().position(|f| f == p).map(|i| Ok(infos[i].clone()));
        let plans = plan_all(&files, &lookup, &ch, &langs);
        assert!(plans.iter().all(|p| p.will_change()), "{:?}", plans.iter().map(|p| (&p.file, &p.notes)).collect::<Vec<_>>());
        let opts = Options { tools: Tools { dir: Some(PathBuf::from("/usr/bin")) }, keep_dates: true, backup_dir: dir.join("backup") };
        let tasks: Vec<Task> = plans.into_iter().enumerate().map(|(i, plan)| Task::Edit { plan, data: format!("f{i}") }).collect();
        let t0 = std::time::Instant::now();
        let r = Runner::start(tasks, 4, opts.clone(), || {});
        let mut records = Vec::new();
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, file, .. } => {
                    assert_eq!(outcome.status, Status::Ok, "{file:?} {:#?}", outcome.log);
                    records.push(outcome.record.unwrap());
                }
                Msg::Finished { .. } => break,
                _ => {}
            }
        }
        eprintln!("edited 60 files in {:?}", t0.elapsed());
        assert_eq!(records.len(), 60);
        for (i, f) in files.iter().enumerate() {
            let info = probe::probe("mkvmerge", f).unwrap();
            assert_eq!(info.title, format!("Show Name - S02E{:02} - Episode {i}", i + 1), "{f:?}");
            let audio = info.of_kind(crate::model::TrackKind::Audio);
            let defaults = audio.iter().filter(|t| t.default).count();
            assert!(defaults <= 1, "{f:?} has {defaults} default audio tracks");
        }
        // second pass: the same changes again should find (almost) nothing to do
        let after: Vec<_> = files.iter().map(|f| probe::probe("mkvmerge", f).unwrap()).collect();
        let lookup2 = |p: &Path| files.iter().position(|f| f == p).map(|i| Ok(after[i].clone()));
        let again = plan_all(&files, &lookup2, &ch, &langs);
        for p in &again {
            for l in &p.lines {
                assert!(
                    matches!(l.what.as_str(), "Tags" | "Cover art") && p.format == Some(crate::model::Format::Matroska) || l.what == "Cover art",
                    "unexpected second-pass change in {:?}: {l:?}",
                    p.file
                );
            }
        }

        let tasks: Vec<Task> = records.into_iter().map(|record| Task::Undo { record, dir: dir.join("backup") }).collect();
        let r = Runner::start(tasks, 4, opts, || {});
        for m in r.rx.iter() {
            match m {
                Msg::Done { outcome, file, .. } => assert_eq!(outcome.status, Status::Ok, "{file:?} {:#?}", outcome.log),
                Msg::Finished { .. } => break,
                _ => {}
            }
        }
        for (i, f) in files.iter().enumerate() {
            if crate::model::Format::of(f) == Some(crate::model::Format::Mp4) {
                assert!(md5(f) == originals[i], "{f:?} not byte-identical after undo");
            } else {
                let now = probe::probe("mkvmerge", f).unwrap();
                assert_eq!(now.title, before[i].title);
                assert_eq!(now.tracks, before[i].tracks);
                assert_eq!(now.attachments.iter().map(|a| &a.name).collect::<Vec<_>>(), before[i].attachments.iter().map(|a| &a.name).collect::<Vec<_>>());
                assert_eq!((now.has_chapters, now.has_global_tags), (before[i].has_chapters, before[i].has_global_tags));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
