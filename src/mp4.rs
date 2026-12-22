//! Reads and edits MP4 / M4V / MOV files directly, without any outside tools.
//!
//! Only the file's index (the `moov` box) is ever changed; the audio and video
//! data are never moved or rewritten:
//!   * if the new index fits where the old one was (plus any spare `free` space
//!     after it), it is written in place;
//!   * otherwise the new index is added at the end of the file and the old one
//!     is marked as spare space. The file grows by the size of the index.
//! Chunk offsets in the index point at the media data, which stays where it is,
//! so they never need to change.
//!
//! Every edit returns the exact bytes it overwrote and the original length, so
//! it can be undone byte for byte.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::model::TrackKind;

/// Extra spare space written after an index that had to move to the end of
/// the file, so later edits fit in place.
const PADDING: u64 = 4096;


/* ------------------------------------------------------------------ boxes */

type Kind = [u8; 4];

const NAM: Kind = [0xA9, b'n', b'a', b'm'];
const DAY: Kind = [0xA9, b'd', b'a', b'y'];
const GEN: Kind = [0xA9, b'g', b'e', b'n'];

/// Containers we may need to change (everything else is kept as raw bytes).
fn is_container(k: &Kind) -> bool {
    matches!(k, b"moov" | b"trak" | b"mdia" | b"udta" | b"meta" | b"ilst" | b"tref")
}

#[derive(Clone, Debug)]
struct Atom {
    kind: Kind,
    body: Body,
}

#[derive(Clone, Debug)]
enum Body {
    Raw(Vec<u8>),
    /// `prefix`: bytes before the first child (version / flags of a full box);
    /// `tail`: unparseable bytes after the last child (e.g. QuickTime's 0 terminator).
    Kids { prefix: Vec<u8>, kids: Vec<Atom>, tail: Vec<u8> },
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn be64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

/// Split `data` into boxes. Anything that doesn't parse as a box ends up in the tail.
fn parse_boxes(data: &[u8]) -> (Vec<Atom>, Vec<u8>) {
    let mut out = Vec::new();
    let mut i = 0usize;
    while data.len() - i >= 8 {
        let size32 = be32(&data[i..]) as u64;
        let kind: Kind = [data[i + 4], data[i + 5], data[i + 6], data[i + 7]];
        let (header, size) = match size32 {
            0 => (8u64, (data.len() - i) as u64),
            1 => {
                if data.len() - i < 16 {
                    break;
                }
                (16, be64(&data[i + 8..]))
            }
            s => (8, s),
        };
        if size < header || size > (data.len() - i) as u64 {
            break;
        }
        let payload = &data[i + header as usize..i + size as usize];
        out.push(Atom { kind, body: parse_body(&kind, payload) });
        i += size as usize;
    }
    (out, data[i..].to_vec())
}

fn parse_body(kind: &Kind, payload: &[u8]) -> Body {
    if !is_container(kind) {
        return Body::Raw(payload.to_vec());
    }
    let prefix_len = if kind == b"meta" {
        // ISO 'meta' is a full box (4 bytes version/flags); QuickTime's isn't.
        if payload.len() >= 8 && &payload[4..8] == b"hdlr" {
            0
        } else {
            4.min(payload.len())
        }
    } else {
        0
    };
    let (kids, tail) = parse_boxes(&payload[prefix_len..]);
    Body::Kids { prefix: payload[..prefix_len].to_vec(), kids, tail }
}

impl Atom {
    fn raw(kind: Kind, data: Vec<u8>) -> Self {
        Atom { kind, body: Body::Raw(data) }
    }
    fn container(kind: Kind) -> Self {
        Atom { kind, body: Body::Kids { prefix: Vec::new(), kids: Vec::new(), tail: Vec::new() } }
    }

    fn payload_len(&self) -> u64 {
        match &self.body {
            Body::Raw(d) => d.len() as u64,
            Body::Kids { prefix, kids, tail } => {
                prefix.len() as u64 + kids.iter().map(|k| k.size()).sum::<u64>() + tail.len() as u64
            }
        }
    }

    fn size(&self) -> u64 {
        let p = self.payload_len();
        if p + 8 > u32::MAX as u64 {
            p + 16
        } else {
            p + 8
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let size = self.size();
        if size > u32::MAX as u64 {
            out.extend_from_slice(&1u32.to_be_bytes());
            out.extend_from_slice(&self.kind);
            out.extend_from_slice(&size.to_be_bytes());
        } else {
            out.extend_from_slice(&(size as u32).to_be_bytes());
            out.extend_from_slice(&self.kind);
        }
        match &self.body {
            Body::Raw(d) => out.extend_from_slice(d),
            Body::Kids { prefix, kids, tail } => {
                out.extend_from_slice(prefix);
                for k in kids {
                    k.write(out);
                }
                out.extend_from_slice(tail);
            }
        }
    }

    fn kids(&self) -> &[Atom] {
        match &self.body {
            Body::Kids { kids, .. } => kids,
            Body::Raw(_) => &[],
        }
    }

    fn kids_mut(&mut self) -> Option<&mut Vec<Atom>> {
        match &mut self.body {
            Body::Kids { kids, .. } => Some(kids),
            Body::Raw(_) => None,
        }
    }

    fn data(&self) -> &[u8] {
        match &self.body {
            Body::Raw(d) => d,
            Body::Kids { .. } => &[],
        }
    }

    fn child(&self, kind: &Kind) -> Option<&Atom> {
        self.kids().iter().find(|a| &a.kind == kind)
    }

    fn child_mut(&mut self, kind: &Kind) -> Option<&mut Atom> {
        self.kids_mut()?.iter_mut().find(|a| &a.kind == kind)
    }

    /// The child `kind`, created (as an empty container) if missing.
    fn ensure(&mut self, kind: Kind, make: impl FnOnce() -> Atom) -> &mut Atom {
        let kids = self.kids_mut().expect("container");
        let pos = match kids.iter().position(|a| a.kind == kind) {
            Some(p) => p,
            None => {
                kids.push(make());
                kids.len() - 1
            }
        };
        &mut kids[pos]
    }

    fn remove(&mut self, kind: &Kind) {
        if let Some(kids) = self.kids_mut() {
            kids.retain(|a| &a.kind != kind);
        }
    }
}

/// Find a child box inside raw (non-container) bytes, e.g. `stsd` inside `minf`.
fn find_raw<'a>(data: &'a [u8], path: &[&Kind]) -> Option<&'a [u8]> {
    let (first, rest) = path.split_first()?;
    let mut i = 0usize;
    while data.len().saturating_sub(i) >= 8 {
        let size = be32(&data[i..]) as usize;
        let (h, size) = match size {
            0 => (8, data.len() - i),
            1 if data.len() - i >= 16 => (16, be64(&data[i + 8..]) as usize),
            s => (8, s),
        };
        if size < h || size > data.len() - i {
            return None;
        }
        if &data[i + 4..i + 8] == *first {
            let inner = &data[i + h..i + size];
            return if rest.is_empty() { Some(inner) } else { find_raw(inner, rest) };
        }
        i += size;
    }
    None
}

/* -------------------------------------------------------------- languages */

fn decode_lang(v: u16) -> String {
    if v == 0 || v == 0x7FFF || v < 0x400 {
        // 0x7FFF / small values are QuickTime "unspecified" codes
        return "und".into();
    }
    let c = |s: u16| (((v >> s) & 0x1F) as u8 + 0x60) as char;
    let s: String = [c(10), c(5), c(0)].iter().collect();
    if s.chars().all(|c| c.is_ascii_lowercase()) {
        s
    } else {
        "und".into()
    }
}

fn encode_lang(code: &str) -> u16 {
    let b: Vec<u8> = code.bytes().map(|c| c.to_ascii_lowercase()).collect();
    if b.len() != 3 || !b.iter().all(|c| c.is_ascii_lowercase()) {
        return encode_lang("und");
    }
    ((b[0] - 0x60) as u16) << 10 | ((b[1] - 0x60) as u16) << 5 | (b[2] - 0x60) as u16
}

/// MP4 stores ISO 639-2/T codes; Matroska and most tools use the /B ones.
const B_T: &[(&str, &str)] = &[
    ("alb", "sqi"),
    ("arm", "hye"),
    ("baq", "eus"),
    ("bur", "mya"),
    ("chi", "zho"),
    ("cze", "ces"),
    ("dut", "nld"),
    ("fre", "fra"),
    ("geo", "kat"),
    ("ger", "deu"),
    ("gre", "ell"),
    ("ice", "isl"),
    ("mac", "mkd"),
    ("mao", "mri"),
    ("may", "msa"),
    ("per", "fas"),
    ("rum", "ron"),
    ("slo", "slk"),
    ("tib", "bod"),
    ("wel", "cym"),
];

pub fn to_terminology(code: &str) -> String {
    B_T.iter().find(|(b, _)| *b == code).map(|(_, t)| t.to_string()).unwrap_or_else(|| code.to_string())
}

pub fn to_bibliographic(code: &str) -> String {
    B_T.iter().find(|(_, t)| *t == code).map(|(b, _)| b.to_string()).unwrap_or_else(|| code.to_string())
}

/* ------------------------------------------------------------------- read */

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub show: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mp4Track {
    /// position among all `trak` boxes
    pub index: usize,
    pub kind: TrackKind,
    pub codec: String,
    /// ISO 639-2/B, e.g. "ger"
    pub language: String,
    pub name: String,
    pub enabled: bool,
    pub channels: Option<u64>,
    pub dimensions: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mp4Info {
    pub title: String,
    pub tags: Tags,
    pub has_cover: bool,
    pub tracks: Vec<Mp4Track>,
}

struct Layout {
    moov_off: u64,
    moov_size: u64,
    /// spare `free` / `skip` space right after moov
    free_after: u64,
    file_len: u64,
    /// the last top-level box, if it runs to the end of the file (size 0)
    open_ended: Option<(u64, u64)>,
    fragmented: bool,
    /// a box claims to run past the end of the file (an unfinished download?)
    truncated: bool,
}

fn layout(f: &mut File) -> Result<Layout, String> {
    let file_len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut pos = 0u64;
    let mut moov: Option<(u64, u64)> = None;
    let mut free_after = 0u64;
    let mut after_moov = false;
    let mut open_ended = None;
    let mut fragmented = false;
    let mut seen_ftyp = false;
    let mut truncated = false;
    while pos + 8 <= file_len {
        f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        let n = f.read(&mut h).map_err(|e| e.to_string())?;
        if n < 8 {
            break;
        }
        let kind: Kind = [h[4], h[5], h[6], h[7]];
        if pos == 0 && !matches!(&kind, b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"pnot" | b"uuid") {
            return Err("This doesn't look like an MP4 or MOV file".into());
        }
        seen_ftyp |= &kind == b"ftyp";
        let size = match be32(&h) as u64 {
            0 => {
                open_ended = Some((pos, file_len - pos));
                file_len - pos
            }
            1 if n >= 16 => be64(&h[8..]),
            s => s,
        };
        if size < 8 || pos + size > file_len {
            // a damaged / cut-short file: stop at what we understand
            truncated = true;
            break;
        }
        match &kind {
            b"moov" if moov.is_none() => {
                moov = Some((pos, size));
                after_moov = true;
            }
            b"free" | b"skip" if after_moov => free_after += size,
            b"moof" => {
                fragmented = true;
                after_moov = false;
            }
            _ => after_moov = false,
        }
        pos += size;
    }
    let _ = seen_ftyp;
    let (moov_off, moov_size) = moov.ok_or("This doesn't look like a complete MP4 / MOV file (its index is missing)")?;
    if pos < file_len && moov.is_some() && pos + 8 > file_len {
        truncated = true;
    }
    Ok(Layout { moov_off, moov_size, free_after, file_len, open_ended, fragmented, truncated })
}

fn read_moov(f: &mut File, l: &Layout) -> Result<Atom, String> {
    if l.moov_size > 512 * 1024 * 1024 {
        return Err("The file's index is unusually large".into());
    }
    f.seek(SeekFrom::Start(l.moov_off)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; l.moov_size as usize];
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;
    let (mut boxes, _) = parse_boxes(&buf);
    match boxes.pop() {
        Some(a) if &a.kind == b"moov" => Ok(a),
        _ => Err("The file's index couldn't be read".into()),
    }
}

fn tkhd_flags(trak: &Atom) -> Option<u32> {
    let d = trak.child(b"tkhd")?.data();
    (d.len() >= 4).then(|| be32(d) & 0x00FF_FFFF)
}

fn track_id(trak: &Atom) -> Option<u32> {
    let d = trak.child(b"tkhd")?.data();
    let off = if d.first() == Some(&1) { 20 } else { 12 };
    (d.len() >= off + 4).then(|| be32(&d[off..]))
}

fn mdhd_lang_offset(mdhd: &[u8]) -> usize {
    if mdhd.first() == Some(&1) {
        32
    } else {
        20
    }
}

fn handler(trak: &Atom) -> Option<Kind> {
    let d = trak.child(b"mdia")?.child(b"hdlr")?.data();
    (d.len() >= 12).then(|| [d[8], d[9], d[10], d[11]])
}

/// The handler's name, unless it's a tool's generic one ("SoundHandler", ...).
fn handler_name(mdia: &Atom) -> Option<String> {
    let d = mdia.child(b"hdlr")?.data();
    let raw = d.get(24..)?;
    let text = if &d[4..8] == b"mhlr" {
        let n = *raw.first()? as usize;
        String::from_utf8_lossy(raw.get(1..1 + n)?).to_string()
    } else {
        String::from_utf8_lossy(raw).trim_end_matches('\0').to_string()
    };
    let l = text.to_ascii_lowercase();
    let generic = ["handler", "core media", "gpac", "l-smash", "iso media", "mainconcept", "apple ", "alias data", "dummy"];
    (!text.trim().is_empty() && !generic.iter().any(|g| l.contains(g))).then(|| text.trim().to_string())
}

fn track_kind(h: &Kind) -> Option<TrackKind> {
    match h {
        b"vide" => Some(TrackKind::Video),
        b"soun" => Some(TrackKind::Audio),
        b"sbtl" | b"text" | b"subt" | b"clcp" => Some(TrackKind::Subtitle),
        _ => None,
    }
}

fn codec_name(fourcc: &[u8]) -> String {
    match fourcc {
        b"avc1" | b"avc3" => "AVC/H.264".into(),
        b"hvc1" | b"hev1" => "HEVC/H.265".into(),
        b"av01" => "AV1".into(),
        b"vp09" => "VP9".into(),
        b"mp4v" => "MPEG-4p2".into(),
        b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => "ProRes".into(),
        b"mp4a" => "AAC".into(),
        b"ac-3" => "AC-3".into(),
        b"ec-3" => "E-AC-3".into(),
        b"Opus" => "Opus".into(),
        b"fLaC" => "FLAC".into(),
        b"alac" => "ALAC".into(),
        b"mlpa" => "TrueHD".into(),
        b"dtsc" | b"dtsh" | b"dtsl" => "DTS".into(),
        b"lpcm" | b"sowt" | b"twos" | b"ipcm" => "PCM".into(),
        b"tx3g" => "Timed text".into(),
        b"wvtt" => "WebVTT".into(),
        b"stpp" => "TTML".into(),
        b"c608" => "CEA-608".into(),
        b"text" => "QuickTime text".into(),
        other => String::from_utf8_lossy(other).trim().to_string(),
    }
}

/// Track IDs used as chapter lists (QuickTime chapters are a hidden text track).
fn chapter_track_ids(moov: &Atom) -> Vec<u32> {
    let mut ids = Vec::new();
    for trak in moov.kids().iter().filter(|a| &a.kind == b"trak") {
        if let Some(chap) = trak.child(b"tref").and_then(|t| t.child(b"chap")) {
            ids.extend(chap.data().chunks_exact(4).map(be32));
        }
    }
    ids
}

fn read_track(index: usize, trak: &Atom) -> Option<Mp4Track> {
    let kind = track_kind(&handler(trak)?)?;
    let mdia = trak.child(b"mdia")?;
    let mdhd = mdia.child(b"mdhd")?.data();
    let lo = mdhd_lang_offset(mdhd);
    let mut language = if mdhd.len() >= lo + 2 {
        decode_lang(u16::from_be_bytes([mdhd[lo], mdhd[lo + 1]]))
    } else {
        "und".into()
    };
    language = to_bibliographic(&language);
    let name = trak
        .child(b"udta")
        .and_then(|u| u.child(b"name"))
        .map(|n| String::from_utf8_lossy(n.data()).trim_end_matches('\0').to_string())
        .unwrap_or_default();
    let name = if name.is_empty() { handler_name(mdia).unwrap_or_default() } else { name };
    let enabled = tkhd_flags(trak).map(|f| f & 1 == 1).unwrap_or(true);

    // codec, size, channels from the first sample description
    let minf = mdia.child(b"minf").map(|m| m.data()).unwrap_or(&[]);
    let stsd = find_raw(minf, &[b"stbl", b"stsd"]).unwrap_or(&[]);
    let mut codec = String::new();
    let mut channels = None;
    let mut dimensions = String::new();
    if stsd.len() >= 16 {
        let entry = &stsd[8..];
        codec = codec_name(&entry[4..8]);
        match kind {
            TrackKind::Video if entry.len() >= 36 => {
                let w = u16::from_be_bytes([entry[32], entry[33]]);
                let h = u16::from_be_bytes([entry[34], entry[35]]);
                if w > 0 && h > 0 {
                    dimensions = format!("{w}x{h}");
                }
            }
            TrackKind::Audio if entry.len() >= 26 => {
                let c = u16::from_be_bytes([entry[24], entry[25]]) as u64;
                if c > 0 {
                    channels = Some(c);
                }
            }
            _ => {}
        }
    }
    Some(Mp4Track { index, kind, codec, language, name, enabled, channels, dimensions })
}

/// A QuickTime-style text in udta: u16 length, u16 language, text.
fn qt_string(d: &[u8]) -> Option<String> {
    if d.len() < 4 {
        return None;
    }
    let len = u16::from_be_bytes([d[0], d[1]]) as usize;
    let text = d.get(4..4 + len)?;
    Some(String::from_utf8_lossy(text).to_string())
}

fn ilst(moov: &Atom) -> Option<&Atom> {
    moov.child(b"udta")?.child(b"meta")?.child(b"ilst")
}

/// The first `data` value of an ilst item: (type, payload)
fn item_data<'a>(ilst: &'a Atom, key: &Kind) -> Option<(u32, &'a [u8])> {
    let item = ilst.child(key)?;
    let d = match &item.body {
        Body::Raw(raw) => find_raw(raw, &[b"data"])?,
        Body::Kids { kids, .. } => kids.iter().find(|a| &a.kind == b"data")?.data(),
    };
    (d.len() >= 8).then(|| (be32(d) & 0x00FF_FFFF, &d[8..]))
}

fn item_text(ilst: &Atom, key: &Kind) -> Option<String> {
    item_data(ilst, key).map(|(_, d)| String::from_utf8_lossy(d).to_string())
}

fn item_int(ilst: &Atom, key: &Kind) -> Option<u32> {
    let (_, d) = item_data(ilst, key)?;
    let mut v: u64 = 0;
    for b in d.iter().take(8) {
        v = v << 8 | *b as u64;
    }
    Some(v as u32)
}

fn read_moov_info(moov: &Atom) -> Mp4Info {
    let mut info = Mp4Info::default();
    let chapters = chapter_track_ids(moov);
    for (i, trak) in moov.kids().iter().filter(|a| &a.kind == b"trak").enumerate() {
        if track_id(trak).map(|id| chapters.contains(&id)).unwrap_or(false) {
            continue;
        }
        if let Some(t) = read_track(i, trak) {
            info.tracks.push(t);
        }
    }
    let qt = |key: &Kind| moov.child(b"udta").and_then(|u| u.child(key)).and_then(|a| qt_string(a.data()));
    if let Some(l) = ilst(moov) {
        info.title = item_text(l, &NAM).unwrap_or_default();
        info.tags.show = item_text(l, b"tvsh");
        info.tags.season = item_int(l, b"tvsn");
        info.tags.episode = item_int(l, b"tves");
        info.tags.year = item_text(l, &DAY);
        info.tags.genre = item_text(l, &GEN);
        info.tags.description = item_text(l, b"desc");
        info.has_cover = l.child(b"covr").is_some();
    }
    if info.title.is_empty() {
        info.title = qt(&NAM).unwrap_or_default();
    }
    if info.tags.year.is_none() {
        info.tags.year = qt(&DAY);
    }
    info
}

pub fn probe(path: &Path) -> Result<Mp4Info, String> {
    let mut f = File::open(path).map_err(|e| format!("Couldn't open the file ({e})"))?;
    let l = layout(&mut f)?;
    let moov = read_moov(&mut f, &l)?;
    Ok(read_moov_info(&moov))
}

/* ------------------------------------------------------------------ write */

#[derive(Clone, Debug, Default)]
pub struct TrackEdit {
    /// position among all `trak` boxes (Mp4Track::index)
    pub index: usize,
    pub enabled: Option<bool>,
    /// ISO 639-2 (either /B or /T)
    pub language: Option<String>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub title: Option<String>,
    pub tags: Tags,
    /// image bytes, and whether they are PNG (else JPEG)
    pub cover: Option<(Vec<u8>, bool)>,
    pub tracks: Vec<TrackEdit>,
}


/// Everything needed to put the file back exactly as it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restore {
    pub original_len: u64,
    /// (offset, original bytes) of every range that was overwritten
    pub patches: Vec<(u64, Vec<u8>)>,
}

impl Restore {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"FMERST1\0".to_vec();
        out.extend_from_slice(&self.original_len.to_be_bytes());
        out.extend_from_slice(&(self.patches.len() as u32).to_be_bytes());
        for (off, bytes) in &self.patches {
            out.extend_from_slice(&off.to_be_bytes());
            out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
            out.extend_from_slice(bytes);
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 20 || &b[..8] != b"FMERST1\0" {
            return None;
        }
        let original_len = be64(&b[8..]);
        let n = be32(&b[16..]) as usize;
        let mut i = 20;
        let mut patches = Vec::with_capacity(n);
        for _ in 0..n {
            let off = be64(b.get(i..i + 8)?);
            let len = be64(b.get(i + 8..i + 16)?) as usize;
            let bytes = b.get(i + 16..i + 16 + len)?.to_vec();
            patches.push((off, bytes));
            i += 16 + len;
        }
        Some(Restore { original_len, patches })
    }
}

fn data_atom(kind_code: u32, payload: &[u8]) -> Atom {
    let mut d = Vec::with_capacity(payload.len() + 8);
    d.extend_from_slice(&(kind_code & 0x00FF_FFFF).to_be_bytes());
    d.extend_from_slice(&[0, 0, 0, 0]);
    d.extend_from_slice(payload);
    Atom::raw(*b"data", d)
}

fn set_item(ilst: &mut Atom, key: Kind, value: Option<Atom>) {
    ilst.remove(&key);
    if let Some(data) = value {
        let mut item = Atom::container(key);
        item.kids_mut().unwrap().push(data);
        ilst.kids_mut().unwrap().push(item);
    }
}

fn text_item(ilst: &mut Atom, key: Kind, value: &str) {
    let v = (!value.is_empty()).then(|| data_atom(1, value.as_bytes()));
    set_item(ilst, key, v);
}

fn int_item(ilst: &mut Atom, key: Kind, value: u32, bytes: usize) {
    let full = value.to_be_bytes();
    set_item(ilst, key, Some(data_atom(21, &full[4 - bytes..])));
}

fn itunes_meta() -> Atom {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(b"mdir");
    hdlr.extend_from_slice(b"appl");
    hdlr.extend_from_slice(&[0u8; 9]);
    Atom {
        kind: *b"meta",
        body: Body::Kids { prefix: vec![0, 0, 0, 0], kids: vec![Atom::raw(*b"hdlr", hdlr)], tail: Vec::new() },
    }
}

/// Container items in ilst need their children parsed (they come in as raw).
fn ilst_mut(moov: &mut Atom) -> &mut Atom {
    let udta = moov.ensure(*b"udta", || Atom::container(*b"udta"));
    let meta = udta.ensure(*b"meta", itunes_meta);
    if let Body::Kids { kids, .. } = &meta.body {
        if !kids.iter().any(|a| &a.kind == b"hdlr") {
            meta.kids_mut().unwrap().insert(0, itunes_meta().kids()[0].clone());
        }
    }
    let ilst = meta.ensure(*b"ilst", || Atom::container(*b"ilst"));
    // items were read as raw bytes; give them children so they can be replaced
    if let Some(items) = ilst.kids_mut() {
        for it in items.iter_mut() {
            if let Body::Raw(d) = &it.body {
                let (kids, tail) = parse_boxes(d);
                it.body = Body::Kids { prefix: Vec::new(), kids, tail };
            }
        }
    }
    ilst
}

/// Update a QuickTime-style udta string, if the file has one (MOV files).
fn update_qt_string(moov: &mut Atom, key: &Kind, value: &str) {
    let Some(udta) = moov.child_mut(b"udta") else { return };
    let Some(a) = udta.child_mut(key) else { return };
    if let Body::Raw(d) = &mut a.body {
        if qt_string(d).is_some() {
            let lang = [d[2], d[3]];
            let mut n = Vec::with_capacity(value.len() + 4);
            let mut cut = value.len().min(u16::MAX as usize);
            while !value.is_char_boundary(cut) {
                cut -= 1;
            }
            n.extend_from_slice(&(cut as u16).to_be_bytes());
            n.extend_from_slice(&lang);
            n.extend_from_slice(&value.as_bytes()[..cut]);
            *d = n;
        }
    }
}

fn apply_to_moov(moov: &mut Atom, edit: &Edit) -> Result<(), String> {
    // tracks
    let mut trak_i = 0usize;
    for trak in moov.kids_mut().unwrap().iter_mut().filter(|a| &a.kind == b"trak") {
        let i = trak_i;
        trak_i += 1;
        let Some(te) = edit.tracks.iter().find(|t| t.index == i) else { continue };
        if let Some(on) = te.enabled {
            if let Some(tkhd) = trak.child_mut(b"tkhd") {
                if let Body::Raw(d) = &mut tkhd.body {
                    if d.len() >= 4 {
                        if on {
                            d[3] |= 1;
                        } else {
                            d[3] &= !1;
                        }
                    }
                }
            }
        }
        if let Some(code) = &te.language {
            let v = encode_lang(&to_terminology(code));
            let mdia = trak.child_mut(b"mdia").ok_or("A track has no media header")?;
            if let Some(mdhd) = mdia.child_mut(b"mdhd") {
                if let Body::Raw(d) = &mut mdhd.body {
                    let lo = mdhd_lang_offset(d);
                    if d.len() >= lo + 2 {
                        d[lo..lo + 2].copy_from_slice(&v.to_be_bytes());
                    }
                }
            }
            // an extended (BCP 47) language would override the one above
            mdia.remove(b"elng");
        }
        if let Some(name) = &te.name {
            if let Some(hdlr) = trak.child_mut(b"mdia").and_then(|m| m.child_mut(b"hdlr")) {
                if let Body::Raw(d) = &mut hdlr.body {
                    if d.len() >= 24 {
                        let quicktime = &d[4..8] == b"mhlr";
                        d.truncate(24);
                        if quicktime {
                            let mut cut = name.len().min(255);
                            while !name.is_char_boundary(cut) {
                                cut -= 1;
                            }
                            let n = &name.as_bytes()[..cut];
                            d.push(n.len() as u8);
                            d.extend_from_slice(n);
                        } else {
                            d.extend_from_slice(name.as_bytes());
                            d.push(0);
                        }
                    }
                }
            }
            let udta = trak.ensure(*b"udta", || Atom::container(*b"udta"));
            udta.remove(b"name");
            if !name.is_empty() {
                udta.kids_mut().unwrap().push(Atom::raw(*b"name", name.as_bytes().to_vec()));
            }
        }
    }

    // file-wide
    let t = &edit.tags;
    let any_tag = edit.title.is_some()
        || t.show.is_some()
        || t.season.is_some()
        || t.episode.is_some()
        || t.year.is_some()
        || t.genre.is_some()
        || t.description.is_some()
        || edit.cover.is_some();
    if any_tag {
        if let Some(title) = &edit.title {
            update_qt_string(moov, &NAM, title);
        }
        if let Some(y) = &t.year {
            update_qt_string(moov, &DAY, y);
        }
        let l = ilst_mut(moov);
        if let Some(title) = &edit.title {
            text_item(l, NAM, title);
        }
        if let Some(v) = &t.show {
            text_item(l, *b"tvsh", v);
        }
        if let Some(v) = t.season {
            int_item(l, *b"tvsn", v, 4);
        }
        if let Some(v) = t.episode {
            int_item(l, *b"tves", v, 4);
        }
        if t.season.is_some() || t.episode.is_some() {
            int_item(l, *b"stik", 10, 1); // media kind: TV show
        }
        if let Some(v) = &t.year {
            text_item(l, DAY, v);
        }
        if let Some(v) = &t.genre {
            text_item(l, GEN, v);
        }
        if let Some(v) = &t.description {
            text_item(l, *b"desc", v);
        }
        if let Some((img, png)) = &edit.cover {
            set_item(l, *b"covr", Some(data_atom(if *png { 14 } else { 13 }, img)));
        }
    }
    Ok(())
}

fn free_box(size: u64) -> Vec<u8> {
    let mut v = vec![0u8; size as usize];
    v[..4].copy_from_slice(&(size as u32).to_be_bytes());
    v[4..8].copy_from_slice(b"free");
    v
}

fn read_at(f: &mut File, off: u64, len: u64) -> Result<Vec<u8>, String> {
    f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
    let mut b = vec![0u8; len as usize];
    f.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

fn write_at(f: &mut File, off: u64, bytes: &[u8]) -> Result<(), String> {
    f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())
}

/// A clear message when Windows won't let the file be changed.
fn write_error(e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!(
            "Windows won't let the app change this file ({e}). It may be open in another program (a player, or Plex reading it), \
             on a drive or share you can only read, or in a folder protected by Windows Security's Controlled folder access \
             (allow Flash Metadata Editor under Virus & threat protection > Ransomware protection)."
        ),
        _ => format!("Couldn't open the file for writing ({e})"),
    }
}

/// What happened to the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    InPlace,
    MovedToEnd,
}

/// Apply `edit` to the file. Returns how to undo it.
///
/// `save` gets that undo data, and the length the file will have, before the first byte of the
/// file is changed; if it fails, the file is left alone. If writing fails part-way, the file is
/// put back straight away.
pub fn apply(path: &Path, edit: &Edit, save: &mut dyn FnMut(&Restore, u64) -> Result<(), String>) -> Result<(Restore, Placement), String> {
    let mut f = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(write_error)?;
    let l = layout(&mut f)?;
    let mut moov = read_moov(&mut f, &l)?;
    apply_to_moov(&mut moov, edit)?;
    let mut new_moov = Vec::with_capacity(moov.size() as usize);
    moov.write(&mut new_moov);
    let new_size = new_moov.len() as u64;

    let mut restore = Restore { original_len: l.file_len, patches: Vec::new() };
    let moov_end = l.moov_off + l.moov_size;
    let at_end = moov_end + l.free_after >= l.file_len && !l.truncated;
    let room = l.moov_size + l.free_after;
    let spare = room.saturating_sub(new_size);

    // Work out every write first: (where, what), in order; None = wait until it's all on the disk.
    let mut writes: Vec<Option<(u64, Vec<u8>)>> = Vec::new();
    let mut cut_to = None;
    let placement;
    if new_size <= room && (spare == 0 || spare >= 8 || at_end) {
        // 1) fits where it is (or the index is the last thing in the file)
        let region = room.min(l.file_len - l.moov_off);
        restore.patches.push((l.moov_off, read_at(&mut f, l.moov_off, region)?));
        let mut bytes = new_moov;
        if spare >= 8 {
            bytes.extend_from_slice(&free_box(spare));
        }
        writes.push(Some((l.moov_off, bytes)));
        if at_end && spare > 0 && spare < 8 {
            cut_to = Some(l.moov_off + new_size);
        }
        placement = Placement::InPlace;
    } else if at_end {
        // the index is last: just let it grow into new space
        restore.patches.push((l.moov_off, read_at(&mut f, l.moov_off, l.file_len - l.moov_off)?));
        let mut bytes = new_moov;
        bytes.extend_from_slice(&free_box(PADDING));
        writes.push(Some((l.moov_off, bytes)));
        placement = Placement::InPlace;
    } else {
        // 2) add the index at the end of the file, then retire the old one
        if l.truncated {
            return Err("This file looks incomplete (cut short), and the new details don't fit in its existing space, so it was left unchanged.".into());
        }
        if l.fragmented {
            return Err("This is a fragmented MP4. Its index can't grow without rewriting the whole file, so it was left unchanged.".into());
        }
        if let Some((off, len)) = l.open_ended {
            // the last box says "runs to the end of the file": give it its real size first
            if len > u32::MAX as u64 {
                return Err("This file's layout doesn't allow adding to its end without rewriting it, so it was left unchanged.".into());
            }
            restore.patches.push((off, read_at(&mut f, off, 4)?));
            writes.push(Some((off, (len as u32).to_be_bytes().to_vec())));
        }
        let mut bytes = new_moov;
        bytes.extend_from_slice(&free_box(PADDING));
        writes.push(Some((l.file_len, bytes)));
        // only once the new index is safely written, turn the old one into spare space
        writes.push(None);
        restore.patches.push((l.moov_off + 4, read_at(&mut f, l.moov_off + 4, 4)?));
        writes.push(Some((l.moov_off + 4, b"free".to_vec())));
        placement = Placement::MovedToEnd;
    }

    let longest = writes.iter().flatten().map(|(off, b)| off + b.len() as u64).fold(l.file_len, u64::max);
    save(&restore, longest)?;

    let done = (|| -> Result<(), String> {
        for w in &writes {
            match w {
                Some((off, bytes)) => write_at(&mut f, *off, bytes)?,
                None => f.sync_all().map_err(|e| e.to_string())?,
            }
        }
        if let Some(len) = cut_to {
            f.set_len(len).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())
    })();
    drop(f);
    if let Err(e) = done {
        return Err(match undo(path, &restore) {
            Ok(()) => format!("{e}. The file was put back as it was."),
            Err(e2) => format!("{e}. {NOT_PUT_BACK} ({e2}); that's tried again the next time Flash Metadata Editor starts."),
        });
    }
    Ok((restore, placement))
}

/// In the error when a file is left half-written.
pub const NOT_PUT_BACK: &str = "The file couldn't be put back yet";

/// A few short pieces of the file that the edit won't touch, to recognise it by later.
pub fn samples(path: &Path, r: &Restore) -> Result<Vec<(u64, Vec<u8>)>, String> {
    const N: u64 = 16;
    const LEN: u64 = 64;
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for i in 0..N {
        let off = r.original_len / N * i;
        let len = LEN.min(r.original_len - off);
        let touched = r.patches.iter().any(|(p, b)| off < p + b.len() as u64 && *p < off + len);
        if len > 0 && !touched {
            out.push((off, read_at(&mut f, off, len)?));
        }
    }
    Ok(out)
}

/// Is this still the file the samples were taken from, whole or part-way through its edit?
pub fn same_file(path: &Path, r: &Restore, longest: u64, samples: &[(u64, Vec<u8>)]) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let Ok(len) = f.metadata().map(|m| m.len()) else { return false };
    let shortest = r.patches.iter().map(|p| p.0).fold(r.original_len, u64::min);
    len >= shortest
        && len <= longest
        && !samples.is_empty()
        && samples.iter().all(|(off, b)| read_at(&mut f, *off, b.len() as u64).is_ok_and(|now| now == *b))
}

/// Put a file back exactly as it was before `apply`.
pub fn undo(path: &Path, r: &Restore) -> Result<(), String> {
    let mut f = OpenOptions::new().read(true).write(true).open(path).map_err(write_error)?;
    // patches were recorded in the order they were made: undo in reverse
    for (off, bytes) in r.patches.iter().rev() {
        write_at(&mut f, *off, bytes)?;
    }
    f.set_len(r.original_len).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        assert_eq!(decode_lang(encode_lang("eng")), "eng");
        assert_eq!(decode_lang(encode_lang("deu")), "deu");
        assert_eq!(to_bibliographic("deu"), "ger");
        assert_eq!(to_terminology("fre"), "fra");
        assert_eq!(decode_lang(0x7FFF), "und");
        assert_eq!(decode_lang(0), "und");
    }

    #[test]
    fn restore_roundtrip() {
        let r = Restore { original_len: 1234, patches: vec![(10, vec![1, 2, 3]), (99, vec![])] };
        assert_eq!(Restore::from_bytes(&r.to_bytes()), Some(r));
    }

    /// Build a tiny but valid-looking file: ftyp, moov (1 audio trak), mdat.
    fn tiny(moov_last: bool) -> Vec<u8> {
        let mut tkhd = vec![0u8; 84];
        tkhd[3] = 3; // enabled + in movie
        tkhd[12..16].copy_from_slice(&1u32.to_be_bytes());
        let mut mdhd = vec![0u8; 24];
        mdhd[20..22].copy_from_slice(&encode_lang("eng").to_be_bytes());
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(b"soun");
        hdlr.extend_from_slice(&[0u8; 13]);
        let mdia = Atom {
            kind: *b"mdia",
            body: Body::Kids {
                prefix: vec![],
                kids: vec![Atom::raw(*b"mdhd", mdhd), Atom::raw(*b"hdlr", hdlr), Atom::raw(*b"minf", vec![])],
                tail: vec![],
            },
        };
        let trak = Atom { kind: *b"trak", body: Body::Kids { prefix: vec![], kids: vec![Atom::raw(*b"tkhd", tkhd), mdia], tail: vec![] } };
        let moov = Atom { kind: *b"moov", body: Body::Kids { prefix: vec![], kids: vec![Atom::raw(*b"mvhd", vec![0; 100]), trak], tail: vec![] } };
        let mut out = Vec::new();
        Atom::raw(*b"ftyp", b"isom\0\0\0\0isom".to_vec()).write(&mut out);
        let mut m = Vec::new();
        moov.write(&mut m);
        let mut mdat = Vec::new();
        Atom::raw(*b"mdat", vec![7u8; 5000]).write(&mut mdat);
        if moov_last {
            out.extend(mdat);
            out.extend(m);
        } else {
            out.extend(m);
            out.extend(mdat);
        }
        out
    }

    fn tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("fme-{}-{name}.mp4", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn long_title() -> Edit {
        Edit { title: Some("A much longer title than before".into()), ..Default::default() }
    }

    #[test]
    fn nothing_is_written_when_the_undo_data_cannot_be_saved() {
        for moov_last in [false, true] {
            let orig = tiny(moov_last);
            let p = tmp(if moov_last { "nosave-end" } else { "nosave-front" }, &orig);
            assert!(apply(&p, &long_title(), &mut |_, _| Err("disk full".into())).is_err());
            assert_eq!(std::fs::read(&p).unwrap(), orig);
            let _ = std::fs::remove_file(p);
        }
    }

    /// Cut the edit off after every possible number of bytes: the undo data saved beforehand
    /// always brings the original back.
    #[test]
    fn a_cut_off_edit_can_always_be_put_back() {
        for moov_last in [false, true] {
            let orig = tiny(moov_last);
            let p = tmp(if moov_last { "cut-end" } else { "cut-front" }, &orig);
            let mut saved = None;
            apply(&p, &long_title(), &mut |r, longest| {
                saved = Some((r.clone(), longest, samples(&p, r)?));
                Ok(())
            })
            .unwrap();
            let after = std::fs::read(&p).unwrap();
            let (r, longest, seen) = saved.unwrap();
            for cut in (0..=after.len()).step_by(37) {
                // the first `cut` bytes are the new ones, the rest still the old ones
                let mut half = after[..cut].to_vec();
                half.extend_from_slice(orig.get(cut..).unwrap_or(&[]));
                std::fs::write(&p, &half).unwrap();
                assert!(same_file(&p, &r, longest, &seen), "cut at {cut}");
                undo(&p, &r).unwrap();
                assert!(std::fs::read(&p).unwrap() == orig, "cut at {cut}");
            }
            // another video saved under the same name isn't touched
            let mut other = orig.clone();
            other.iter_mut().for_each(|b| *b = b.wrapping_add(1));
            std::fs::write(&p, &other).unwrap();
            assert!(!same_file(&p, &r, longest, &seen));
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn edit_grows_moves_to_end_and_undoes() {
        let orig = tiny(false);
        let p = tmp("front", &orig);
        let before = probe(&p).unwrap();
        assert_eq!(before.tracks.len(), 1);
        assert_eq!(before.tracks[0].language, "eng");
        assert!(before.tracks[0].enabled);

        let edit = Edit {
            title: Some("A much longer title than before".into()),
            tracks: vec![TrackEdit { index: 0, enabled: Some(false), language: Some("ger".into()), name: Some("Deutsch".into()) }],
            tags: Tags { show: Some("Show".into()), season: Some(1), episode: Some(5), ..Default::default() },
            ..Default::default()
        };
        let (restore, place) = apply(&p, &edit, &mut |_, _| Ok(())).unwrap();
        assert_eq!(place, Placement::MovedToEnd);
        let after = probe(&p).unwrap();
        assert_eq!(after.title, "A much longer title than before");
        assert_eq!(after.tracks[0].language, "ger");
        assert_eq!(after.tracks[0].name, "Deutsch");
        assert!(!after.tracks[0].enabled);
        assert_eq!(after.tags.show.as_deref(), Some("Show"));
        assert_eq!(after.tags.season, Some(1));
        assert_eq!(after.tags.episode, Some(5));
        // media data untouched
        let now = std::fs::read(&p).unwrap();
        let mdat_at = orig.windows(4).position(|w| w == b"mdat").unwrap();
        assert_eq!(&now[mdat_at..mdat_at + 5000], &orig[mdat_at..mdat_at + 5000]);

        // a second, smaller edit now fits in place
        let edit2 = Edit { title: Some("Short".into()), ..Default::default() };
        let (restore2, place2) = apply(&p, &edit2, &mut |_, _| Ok(())).unwrap();
        assert_eq!(place2, Placement::InPlace);
        assert_eq!(probe(&p).unwrap().title, "Short");

        undo(&p, &restore2).unwrap();
        assert_eq!(probe(&p).unwrap().title, "A much longer title than before");
        undo(&p, &restore).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), orig);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn moov_at_end_grows_in_place() {
        let orig = tiny(true);
        let p = tmp("end", &orig);
        let edit = Edit { title: Some("Title".into()), ..Default::default() };
        let (restore, place) = apply(&p, &edit, &mut |_, _| Ok(())).unwrap();
        assert_eq!(place, Placement::InPlace);
        assert_eq!(probe(&p).unwrap().title, "Title");
        undo(&p, &restore).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), orig);
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod real_files {
    use super::*;

    /// FME_FILE=path cargo test real_edit -- --ignored
    #[test]
    #[ignore]
    fn real_edit() {
        let p = std::path::PathBuf::from(std::env::var("FME_FILE").unwrap());
        let restore_path = p.with_extension("restore");
        if std::env::var("FME_UNDO").is_ok() {
            let r = Restore::from_bytes(&std::fs::read(&restore_path).unwrap()).unwrap();
            undo(&p, &r).unwrap();
            return;
        }
        let info = probe(&p).unwrap();
        eprintln!("BEFORE {info:#?}");
        let cover = std::fs::read("/tmp/media/poster.jpg").ok().map(|b| (b, false));
        let mut tracks = Vec::new();
        for t in &info.tracks {
            if t.kind == TrackKind::Audio {
                let first = tracks.is_empty();
                tracks.push(TrackEdit {
                    index: t.index,
                    enabled: Some(!first),
                    language: Some(if first { "ger".into() } else { "fre".into() }),
                    name: Some(format!("Audio {}", t.index)),
                });
            }
        }
        let edit = Edit {
            title: Some("The Expanse - S01E05 - Back to the Butcher".into()),
            tags: Tags {
                show: Some("The Expanse".into()),
                season: Some(1),
                episode: Some(5),
                year: Some("2015".into()),
                genre: Some("Sci-Fi".into()),
                description: Some("Holden and crew...".into()),
            },
            cover,
            tracks,
        };
        let (r, place) = apply(&p, &edit, &mut |_, _| Ok(())).unwrap();
        eprintln!("PLACEMENT {place:?}");
        std::fs::write(&restore_path, r.to_bytes()).unwrap();
        eprintln!("AFTER {:#?}", probe(&p).unwrap());
    }
}

#[cfg(test)]
mod damaged {
    #[test]
    #[ignore]
    fn damaged_files_fail_cleanly() {
        for f in ["cut-front.mp4", "cut-end.mp4", "notvideo.mp4", "empty.mov"] {
            let p = std::path::PathBuf::from("/tmp/bad").join(f);
            let before = std::fs::read(&p).unwrap();
            let probe = super::probe(&p);
            let edit = super::Edit { title: Some("x".repeat(500)), ..Default::default() };
            let applied = super::apply(&p, &edit, &mut |_, _| Ok(()));
            eprintln!("{f}: probe={:?} apply={:?}", probe.as_ref().map(|i| i.tracks.len()), applied.as_ref().map(|r| r.1));
            if applied.is_err() {
                assert_eq!(std::fs::read(&p).unwrap(), before, "{f} changed although the edit failed");
            }
        }
    }
}
