//! Where the records live: `/service-map/repos/<remote>/needs/<name>` and
//! `/service-map/repos/<remote>/provides/<name>`, where `<remote>` is the
//! repository's remote in identity form. A remote holds slashes, such as
//! `example-org/app` or `gitlab.com/group/sub/app`, so a record's path is
//! read back by its last two segments.

use board_model::LogicalPath;

/// The directory every record is under.
pub(crate) const ROOT: &str = "/service-map/repos/";

/// Which of a repository's two directories a record is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Needs,
    Provides,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Self::Needs => "needs",
            Self::Provides => "provides",
        }
    }
}

/// The directory of `origin`'s records, where `origin` is a remote in
/// identity form, ending in `/`.
pub(crate) fn repository(origin: &str) -> String {
    format!("{ROOT}{origin}/")
}

/// The path of `origin`'s need or provide `name`, or none when the two do
/// not make a logical path of exactly that shape, such as a name that holds
/// a `/`.
pub(crate) fn record(origin: &str, side: Side, name: &str) -> Option<String> {
    let path = format!("{}{}/{name}", repository(origin), side.word());
    let parsed: LogicalPath = path.parse().ok()?;
    let read = read(parsed.as_str())?;
    (read == (origin, side, name)).then(|| parsed.to_string())
}

/// The remote, side and name that `path` names, or none when it is not
/// a record path of this plugin's.
pub(crate) fn read(path: &str) -> Option<(&str, Side, &str)> {
    let rest = path.strip_prefix(ROOT)?;
    let (directory, name) = rest.rsplit_once('/')?;
    let (origin, side) = directory.rsplit_once('/')?;
    let side = match side {
        "needs" => Side::Needs,
        "provides" => Side::Provides,
        _ => return None,
    };
    (!origin.is_empty() && !name.is_empty()).then_some((origin, side, name))
}
