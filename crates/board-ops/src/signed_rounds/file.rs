//! The owner's file, opened once with `O_NOFOLLOW` through a descriptor of
//! its folder and read through the file's own descriptor, so a rename or a
//! link made after the open changes nothing read. Board walks to it from
//! the folder above the owner's home, through the home, `.config` and
//! `.config/board`, and a folder on another device than the one above it,
//! as a disk image attached over it makes it, reads every board on.

use std::path::Path;

use board_plugin::descriptor::{self, Unread};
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
    listed_as(file, &|_, device| device)
}

/// [`listed`], taking each folder's device as `device` reports it from its
/// path and its `st_dev`, as `descriptor::read_below_as` does; tests stub a
/// mount with it.
pub(super) fn listed_as(file: &SignedRoundsFile, device: &dyn Fn(&Path, u64) -> u64) -> Listed {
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
    match descriptor::read_below_as(path, LEVELS, MOST_BYTES, device) {
        Ok(bytes) => parsed(&bytes),
        Err(Unread::Missing) => Listed::Missing(format!(
            "there is no file at {}, so no board's owner checks need signed rounds",
            path.display()
        )),
        Err(Unread::TooLarge(bytes)) => Listed::Doubtful(format!(
            "holds {bytes} bytes, more than the {MOST_BYTES} it may"
        )),
        Err(Unread::Mounted(point)) => Listed::Doubtful(format!(
            "cannot be trusted: {} is on another device than the folder above it, as a disk \
             image or another file system mounted there makes it, and a mount can hide the \
             file; detach what is mounted at {}",
            point.display(),
            point.display()
        )),
        Err(unread) => Listed::Doubtful(format!("cannot be read: {unread}")),
    }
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
