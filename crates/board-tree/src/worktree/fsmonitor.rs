//! Optional `git fsmonitor--daemon` IPC client and git-metadata stamp.

use std::io::Read;
use std::path::Path;

use crate::git::Repository;
use crate::mounts::stamp_paths;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsMonitorReply {
    Clean(String),
    Dirty(String),
}

impl Repository {
    pub fn fsmonitor_query(&self, token: &str) -> Option<FsMonitorReply> {
        query_socket(&self.git().git_dir().join("fsmonitor--daemon.ipc"), token)
    }

    /// Hex digest of git index, config, and exclude metadata.
    pub fn git_stamp(&self) -> Option<String> {
        let git = self.git();
        let (d, c) = (git.git_dir(), git.common_dir());
        let mut paths = vec![
            git.index_path(),
            d.join("info/exclude"),
            d.join("config"),
            d.join("config.worktree"),
        ];
        if c != d {
            paths.extend([c.join("config"), c.join("info/exclude")]);
        }
        let ex = git
            .config_snapshot()
            .trusted_path("core.excludesFile")
            .ok()?;
        paths.extend(
            ex.or_else(|| gix::path::env::home_dir().map(|p| p.join(".config/git/ignore"))),
        );
        stamp_paths(&paths)
    }
}

pub(crate) fn encode_request(token: &str) -> Option<Vec<u8>> {
    if token.is_empty() {
        return Some(b"0000".to_vec());
    }
    let len = token.len().checked_add(4).filter(|&n| n <= 0xffff)?;
    Some(format!("{len:04x}{token}0000").into_bytes())
}

pub(crate) fn read_reply(reader: &mut impl Read) -> Option<FsMonitorReply> {
    let (mut buf, mut hdr) = (Vec::new(), [0_u8; 4]);
    loop {
        reader.read_exact(&mut hdr).ok()?;
        let len = usize::from_str_radix(std::str::from_utf8(&hdr).ok()?, 16).ok()?;
        if len == 0 {
            break;
        }
        let (body, start) = (len.checked_sub(4)?, buf.len());
        if start.saturating_add(body) > 1 << 20 {
            break;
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
