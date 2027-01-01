//! Optional `git fsmonitor--daemon` IPC client and git-metadata stamp.

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::git::Repository;
use crate::mounts::{Stamp, shared_config_stamp};

/// Git's `LARGE_PACKET_MAX` (`0xfff0`, 65520 bytes including the 4-byte length header).
pub(crate) const LARGE_PACKET_MAX: usize = 65520;

/// Upper bound on total decoded pkt-line reply payload (1 MiB).
pub(crate) const MAX_REPLY_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsMonitorReply {
    Clean(String),
    Dirty(String),
}

impl Repository {
    pub fn fsmonitor_query(&self, token: &str) -> Option<FsMonitorReply> {
        query_socket(&self.git().git_dir().join("fsmonitor--daemon.ipc"), token)
    }

    /// Hex digest of git index, config (including global/system and includes),
    /// and exclude metadata.
    pub fn git_stamp(&self) -> Option<String> {
        self.git_stamp_with(&mut gix::path::env::var)
    }

    pub(crate) fn git_stamp_with(
        &self,
        env_var: &mut dyn FnMut(&str) -> Option<OsString>,
    ) -> Option<String> {
        let global_cfg = env_var("GIT_CONFIG_GLOBAL");
        let mut non_empty = |name: &str| env_var(name).filter(|v| !v.is_empty());
        let git = self.git();
        let (d, c) = (git.git_dir(), git.common_dir());
        let mut stamp = Stamp::new(shared_config_stamp(self)?);
        let mut seen = HashSet::new();
        for cfg in [d.join("config"), d.join("config.worktree")] {
            stamp.config(&cfg, &mut seen, 0)?;
        }
        if c != d {
            stamp.config(&c.join("config"), &mut seen, 0)?;
        }
        match global_cfg {
            Some(global) if !global.is_empty() => {
                let path = Path::new(&global);
                if path != Path::new("/dev/null") {
                    stamp.config(path, &mut seen, 0)?;
                }
            }
            Some(_) => {}
            None => {
                if let Some(home) = non_empty("HOME") {
                    stamp.config(&PathBuf::from(home).join(".gitconfig"), &mut seen, 0)?;
                }
                if let Some(xdg) = gix::path::env::xdg_config("config", &mut non_empty) {
                    stamp.config(&xdg, &mut seen, 0)?;
                }
            }
        }
        stamp.file(&git.index_path())?;
        stamp.file(&d.join("info/exclude"))?;
        if c != d {
            stamp.file(&c.join("info/exclude"))?;
        }
        let ex = git
            .config_snapshot()
            .trusted_path("core.excludesFile")
            .ok()?
            .or_else(|| gix::path::env::xdg_config("ignore", &mut non_empty));
        if let Some(ex) = ex.filter(|p| p != Path::new("/dev/null")) {
            stamp.file(&ex)?;
        }
        Some(stamp.hex())
    }
}

pub(crate) fn encode_request(token: &str) -> Option<Vec<u8>> {
    if token.is_empty() {
        return Some(b"0000".to_vec());
    }
    let len = token
        .len()
        .checked_add(4)
        .filter(|&n| n <= LARGE_PACKET_MAX)?;
    Some(format!("{len:04x}{token}0000").into_bytes())
}

pub(crate) fn read_reply(reader: &mut impl Read) -> Option<FsMonitorReply> {
    let (mut buf, mut hdr) = (Vec::new(), [0_u8; 4]);
    loop {
        reader.read_exact(&mut hdr).ok()?;
        if !hdr.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let len = usize::from_str_radix(std::str::from_utf8(&hdr).ok()?, 16).ok()?;
        if len == 0 {
            break;
        }
        if len > LARGE_PACKET_MAX {
            return None;
        }
        let body = len.checked_sub(4).filter(|&b| b > 0)?;
        let start = buf.len();
        if start.saturating_add(body) > MAX_REPLY_BYTES {
            return None;
        }
        buf.resize(start + body, 0);
        reader.read_exact(&mut buf[start..]).ok()?;
    }
    let nul = buf.iter().position(|&b| b == 0)?;
    let token = std::str::from_utf8(&buf[..nul])
        .ok()
        .filter(|t| !t.is_empty())?
        .to_owned();
    let dirty = buf[nul + 1..].iter().any(|&b| b != 0);
    Some(if dirty {
        FsMonitorReply::Dirty(token)
    } else {
        FsMonitorReply::Clean(token)
    })
}

#[cfg(unix)]
fn query_socket(socket: &Path, token: &str) -> Option<FsMonitorReply> {
    use std::io::Write as _;
    let mut s = std::os::unix::net::UnixStream::connect(socket).ok()?;
    let t = Some(std::time::Duration::from_millis(250));
    let _ = (s.set_read_timeout(t), s.set_write_timeout(t));
    s.write_all(&encode_request(token)?).ok()?;
    read_reply(&mut s)
}

#[cfg(not(unix))]
fn query_socket(_socket: &Path, _token: &str) -> Option<FsMonitorReply> {
    None
}
