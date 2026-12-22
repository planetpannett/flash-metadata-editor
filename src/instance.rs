//! Single instance. Selecting several files in Explorer and choosing
//! "Edit with Flash Metadata Editor" starts the program once per file; every
//! launch after the first hands its files to the window that is already
//! open (over a loopback-only socket) and exits.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PORT: u16 = 48178;
const MAGIC: &str = "FLASH-METADATA-EDITOR/1";

/// Files sent by later launches, delivered to the running window.
pub struct Inbox {
    pub rx: Receiver<Vec<PathBuf>>,
    wake: Arc<Mutex<Option<Box<dyn Fn() + Send>>>>,
}

impl Inbox {
    /// Called once the UI exists, so new files can wake it up.
    pub fn set_waker(&self, f: impl Fn() + Send + 'static) {
        if let Ok(mut w) = self.wake.lock() {
            *w = Some(Box::new(f));
        }
    }
}

fn addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], PORT))
}

fn absolute(p: &PathBuf) -> PathBuf {
    if p.is_absolute() {
        p.clone()
    } else {
        std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.clone())
    }
}

/// Become the running instance, or hand `files` to the one already running.
/// Returns `None` when another window took the files (this process should exit).
pub fn claim(files: &[PathBuf]) -> Option<Inbox> {
    let (tx, rx) = channel();
    let wake: Arc<Mutex<Option<Box<dyn Fn() + Send>>>> = Arc::new(Mutex::new(None));
    match TcpListener::bind(addr()) {
        Ok(listener) => {
            let w = wake.clone();
            thread::spawn(move || serve(listener, tx, w));
            Some(Inbox { rx, wake })
        }
        Err(_) => {
            if send(files).is_ok() {
                None
            } else {
                // something else owns the port: just run normally
                Some(Inbox { rx, wake })
            }
        }
    }
}

fn send(files: &[PathBuf]) -> std::io::Result<()> {
    let mut s = TcpStream::connect_timeout(&addr(), Duration::from_millis(1500))?;
    let mut msg = format!("{MAGIC}\n");
    for f in files {
        msg.push_str(&absolute(f).to_string_lossy());
        msg.push('\n');
    }
    s.write_all(msg.as_bytes())?;
    s.flush()
}

fn serve(listener: TcpListener, tx: Sender<Vec<PathBuf>>, wake: Arc<Mutex<Option<Box<dyn Fn() + Send>>>>) {
    for stream in listener.incoming().flatten() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let mut lines = BufReader::new(stream).lines();
        if lines.next().and_then(|l| l.ok()).as_deref() != Some(MAGIC) {
            continue;
        }
        let files: Vec<PathBuf> = lines.map_while(|l| l.ok()).filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect();
        if tx.send(files).is_err() {
            break;
        }
        if let Ok(w) = wake.lock() {
            if let Some(f) = w.as_ref() {
                f();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_hands_over_files() {
        let first = claim(&[]).expect("first instance");
        let handed = claim(&[PathBuf::from("/videos/a.mkv"), PathBuf::from("/videos/b.mkv")]);
        assert!(handed.is_none(), "second launch should hand over");
        let got = first.rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(got, vec![PathBuf::from("/videos/a.mkv"), PathBuf::from("/videos/b.mkv")]);
    }
}
