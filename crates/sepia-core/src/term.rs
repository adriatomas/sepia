//! Integrated terminal: real PTYs running the user's login shell in the repo folder.
//!
//! Output is pushed to a [`TermSink`] as UTF-8 text (multi-byte characters split
//! across reads are stitched back together); the shells live until they exit, the
//! UI closes them, or the [`Terminals`] owner is dropped.

use crate::error::{Error, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TermEvent {
    Output { id: u32, data: String },
    Exit { id: u32, code: Option<u32> },
}

pub type TermSink = Box<dyn Fn(TermEvent) + Send + Sync>;

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

type Sessions = Arc<Mutex<HashMap<u32, Session>>>;

#[derive(Default)]
pub struct Terminals {
    sessions: Sessions,
    next: AtomicU32,
    sink: Arc<RwLock<Option<TermSink>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Opened {
    pub id: u32,
    /// Shell name for the panel title (`zsh`, `bash`…).
    pub shell: String,
}

fn internal(e: impl std::fmt::Display) -> Error {
    Error::Internal(format!("terminal: {e}"))
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.clamp(2, 500), cols: cols.clamp(2, 1000), pixel_width: 0, pixel_height: 0 }
}

impl Terminals {
    pub fn set_sink(&self, sink: TermSink) {
        *self.sink.write().unwrap() = Some(sink);
    }

    /// Start a terminal in `cwd`. `program` = `None` runs the user's login shell.
    pub fn open(&self, cwd: &Path, cols: u16, rows: u16, program: Option<&[String]>) -> Result<Opened> {
        if !cwd.is_dir() {
            return Err(Error::InvalidParams(format!("not a folder: {}", cwd.display())));
        }
        let pair = native_pty_system().openpty(size(cols, rows)).map_err(internal)?;
        let (mut cmd, shell) = match program {
            Some([prog, args @ ..]) => {
                let mut c = CommandBuilder::new(prog);
                c.args(args);
                (c, prog.clone())
            }
            // the login shell from $SHELL / the user database, started as `-zsh`
            _ => (CommandBuilder::new_default_prog(), std::env::var("SHELL").unwrap_or_else(|_| "zsh".into())),
        };
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", crate::APP_NAME);
        if std::env::var_os("LANG").is_none() {
            // apps started from Finder have no locale: without it zsh mangles UTF-8
            cmd.env("LANG", "en_US.UTF-8");
        }
        let child = pair.slave.spawn_command(cmd).map_err(internal)?;
        drop(pair.slave); // only the child keeps the slave side open: EOF when it exits
        let reader = pair.master.try_clone_reader().map_err(internal)?;
        let writer = pair.master.take_writer().map_err(internal)?;
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.sessions
            .lock()
            .unwrap()
            .insert(id, Session { master: pair.master, writer, child });
        let (sink, sessions) = (self.sink.clone(), self.sessions.clone());
        std::thread::Builder::new()
            .name(format!("pty-{id}"))
            .spawn(move || pump(id, reader, sink, sessions))
            .map_err(internal)?;
        let shell = Path::new(&shell)
            .file_name()
            .map(|s| s.to_string_lossy().trim_start_matches('-').to_string())
            .unwrap_or(shell);
        Ok(Opened { id, shell })
    }

    pub fn write(&self, id: u32, data: &str) -> Result<()> {
        let mut all = self.sessions.lock().unwrap();
        let s = all.get_mut(&id).ok_or_else(|| gone(id))?;
        s.writer.write_all(data.as_bytes()).map_err(internal)?;
        s.writer.flush().map_err(internal)
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) -> Result<()> {
        let all = self.sessions.lock().unwrap();
        let s = all.get(&id).ok_or_else(|| gone(id))?;
        s.master.resize(size(cols, rows)).map_err(internal)
    }

    /// Kill the shell; closing the PTY also hangs up whatever it was running.
    pub fn close(&self, id: u32) {
        if let Some(mut s) = self.sessions.lock().unwrap().remove(&id) {
            let _ = s.child.kill();
        }
    }

    pub fn count(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        for (_, mut s) in self.sessions.lock().unwrap().drain() {
            let _ = s.child.kill();
        }
    }
}

fn gone(id: u32) -> Error {
    Error::InvalidParams(format!("terminal {id} is closed"))
}

fn emit(sink: &RwLock<Option<TermSink>>, ev: TermEvent) {
    if let Some(f) = sink.read().unwrap().as_ref() {
        f(ev);
    }
}

fn pump(id: u32, mut reader: Box<dyn Read + Send>, sink: Arc<RwLock<Option<TermSink>>>, sessions: Sessions) {
    let mut buf = [0u8; 16 * 1024];
    let mut pending = Vec::new();
    loop {
        // macOS reports the closed slave side as EIO rather than EOF
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        let data = take_utf8(&mut pending);
        if !data.is_empty() {
            emit(&sink, TermEvent::Output { id, data });
        }
    }
    let code = sessions
        .lock()
        .unwrap()
        .remove(&id)
        .and_then(|mut s| s.child.wait().ok())
        .map(|st| st.exit_code());
    emit(&sink, TermEvent::Exit { id, code });
}

/// Decode as much of `buf` as possible. An incomplete multi-byte sequence at the
/// end stays in `buf` for the next read; invalid bytes become U+FFFD.
pub fn take_utf8(buf: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(buf) {
            Ok(s) => {
                out.push_str(s);
                buf.clear();
                return out;
            }
            Err(e) => {
                let valid = e.valid_up_to();
                out.push_str(std::str::from_utf8(&buf[..valid]).unwrap_or_default());
                match e.error_len() {
                    None => {
                        buf.drain(..valid);
                        return out;
                    }
                    Some(bad) => {
                        out.push('\u{FFFD}');
                        buf.drain(..valid + bad);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::take_utf8;

    #[test]
    fn utf8_split_across_reads_is_stitched() {
        let bytes = "línea ñ 🌊".as_bytes();
        let cut = bytes.len() - 2; // in the middle of the emoji
        let mut buf = bytes[..cut].to_vec();
        assert_eq!(take_utf8(&mut buf), "línea ñ ");
        assert_eq!(buf.len(), 2);
        buf.extend_from_slice(&bytes[cut..]);
        assert_eq!(take_utf8(&mut buf), "🌊");
        assert!(buf.is_empty());
    }

    #[test]
    fn invalid_bytes_become_replacement() {
        let mut buf = vec![b'a', 0xff, b'b'];
        assert_eq!(take_utf8(&mut buf), "a\u{FFFD}b");
        assert!(buf.is_empty());
    }
}
