//! The owner's file, opened once with `O_NOFOLLOW` through a descriptor of
//! its folder and read through the file's own descriptor, so a rename or a
//! link made after the open changes nothing read. Board walks to it from
//! the folder above the owner's home, through the home, `.config` and
//! `.config/board`, and a folder on another device or, on Linux, another
//! mount than the one above it, as a disk image or a bind mount over it
//! makes it, reads every board on. On Linux, so does a run in a user
//! namespace other than the first, whose own mounts could hide the file.

use std::path::Path;

use board_plugin::descriptor::{self, Place, Unread};
use serde::Deserialize;

use super::{Entry, FILE_TYPE, Listed, MOST_BOARDS, MOST_BYTES, Named, SignedRoundsFile};

/// The file's one object. Unknown fields are refused, so a field the owner
/// misspells reads every board on.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    #[serde(rename = "$type")]
    tag: String,
    boards: Vec<Entry>,
}

/// The folders between the folder Board's walk to the file starts from and
/// the file: the owner's home, `.config` and `.config/board`.
const LEVELS: usize = 3;

/// What `file` says.
pub(super) fn listed(file: &SignedRoundsFile) -> Listed {
    listed_as(file, &|_, place| place)
}

/// [`listed`], taking each folder's place as `place` reports it from its
/// path and its device and mount, as `descriptor::read_below_as` does;
/// tests stub a mount with it.
pub(super) fn listed_as(file: &SignedRoundsFile, place: &dyn Fn(&Path, Place) -> Place) -> Listed {
    let path = match &file.named {
        Named::At(path) => path,
        Named::Unnamed => {
            return Listed::Doubtful(
                "is not named by the host this plugin call runs in".to_owned(),
            );
        }
        Named::Loader(name) => {
            return Listed::Doubtful(format!(
                "is not trusted: Board's environment sets {name}, which makes the dynamic \
                 loader load other code into Board, and that code could answer the passwd \
                 lookup with another home; run Board without {name}"
            ));
        }
        Named::NoOwnerHome => {
            return Listed::Doubtful(
                "cannot be read: Board found no owner's home in the passwd entry, which a \
                 process can bring about by denying itself the passwd lookup"
                    .to_owned(),
            );
        }
    };
    if let Some(why) = confined() {
        return Listed::Doubtful(why);
    }
    match descriptor::read_below_as(path, LEVELS, MOST_BYTES, place) {
        Ok(bytes) => parsed(&bytes),
        Err(Unread::Missing) => Listed::Missing(format!(
            "there is no file at {}, so no board's owner checks need signed rounds",
            path.display()
        )),
        Err(Unread::TooLarge(bytes)) => Listed::Doubtful(format!(
            "holds {bytes} bytes, more than the {MOST_BYTES} it may"
        )),
        Err(Unread::Mounted(point)) => Listed::Doubtful(format!(
            "cannot be trusted: {} is on another device or mount than the folder above it, as \
             a disk image, another file system or a bind mount there makes it, and a mount can \
             hide the file; detach what is mounted at {}",
            point.display(),
            point.display()
        )),
        Err(unread) => Listed::Doubtful(format!("cannot be read: {unread}")),
    }
}

/// Why Board cannot trust the walk to the file because it runs in a user
/// namespace other than the first, given its uid map as read; none in the
/// first namespace.
#[cfg_attr(
    not(any(target_os = "linux", test)),
    expect(dead_code, reason = "only Linux has user namespaces")
)]
pub(super) fn namespaced(map: Result<String, String>) -> Option<String> {
    match map {
        Ok(text) if text.split_whitespace().eq(["0", "0", "4294967295"]) => None,
        Ok(text) => Some(format!(
            "cannot be trusted: Board runs in a user namespace other than the first (its uid \
             map is {:?}), whose own mounts can hide the file; run Board outside that namespace",
            text.trim()
        )),
        Err(why) => Some(format!(
            "cannot be trusted: Board cannot read its uid map ({why}), so it cannot tell whether \
             it runs in a user namespace whose own mounts can hide the file"
        )),
    }
}

/// On Linux, why a run in a user namespace other than the first cannot
/// trust the walk ([`namespaced`]).
#[cfg(target_os = "linux")]
fn confined() -> Option<String> {
    namespaced(descriptor::uid_map().map_err(|unread| unread.to_string()))
}

/// Elsewhere none: a mount there gives a new device, which the walk sees.
#[cfg(not(target_os = "linux"))]
fn confined() -> Option<String> {
    None
}

/// What the file's `bytes` say.
fn parsed(bytes: &[u8]) -> Listed {
    let listing: Listing = match serde_json::from_slice(bytes) {
        Ok(listing) => listing,
        Err(error) => return Listed::Doubtful(format!("does not parse: {error}")),
    };
    if listing.tag != FILE_TYPE {
        return Listed::Doubtful(format!("has the $type {:?}, not {FILE_TYPE}", listing.tag));
    }
    if listing.boards.len() > MOST_BOARDS {
        return Listed::Doubtful(format!(
            "lists {} boards, more than the {MOST_BOARDS} it may",
            listing.boards.len()
        ));
    }
    if let Some(bad) =
        (listing.boards.iter()).find(|each| !board_plugin::shape::host_path(&each.path))
    {
        return Listed::Doubtful(format!(
            "lists the path {:?}, which is not absolute and normalised",
            bad.path
        ));
    }
    Listed::Boards(listing.boards)
}
