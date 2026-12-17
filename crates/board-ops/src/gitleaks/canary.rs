//! The check token every `gitleaks stdin` input ends with, so a scan
//! proves gitleaks did not skip its input. gitleaks scans nothing and
//! exits 0 when the first bytes it reads match a file type it does not
//! read, and some types are matched at a fixed offset (`DICM` at byte 128,
//! `ustar` at 257, `CD001` at 32769), so no first line Board adds can rule
//! every skip out. A report that lacks the token is a skipped input. The
//! token proves only that gitleaks did not skip the input and read to its
//! end. The windows of [`super::windows`] are what keep each match up to
//! 12,000 bytes whole in one of gitleaks's fragments.

use std::time::Duration;

use super::windows::Layout;
use super::{LEAD, Reported};

/// The time a scan is given for each MiB gitleaks reads, past its least
/// deadline. gitleaks 8.30.1 read 20 MB of dense random text in 12 s, about
/// 1.6 MiB a second, on an idle Apple silicon Mac, so this leaves a loaded
/// machine about six times that.
pub const PER_MIB: Duration = Duration::from_secs(4);

/// The characters of the token's random part. The letter l is left out, in
/// both cases, so a scan of an input that gitleaks read is never reported
/// as skipped because of the token.
pub(super) const ALPHABET: &[u8; 60] =
    b"ABCDEFGHIJKMNOPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz0123456789";

/// The largest multiple of the alphabet's length that a byte's 256 values
/// hold. A byte below it stands for each character equally often.
pub(super) const EVEN: usize = 256 - 256 % ALPHABET.len();

/// How many random characters follow the token's prefix, as gitleaks's
/// `github-pat` rule needs.
const RANDOM: usize = 36;

/// A token gitleaks's `github-pat` rule reports, made for one scan: its
/// prefix from two pieces, so no source line holds one, and 36 random
/// characters, so no input can know it. `None` when the system gives no
/// random bytes.
pub(super) fn fresh() -> Option<String> {
    let mut token = ["gh", "p_"].concat();
    let mut drawn = [0_u8; 64];
    while token.len() < 4 + RANDOM {
        getrandom::fill(&mut drawn).ok()?;
        for byte in drawn
            .into_iter()
            .map(usize::from)
            .filter(|byte| *byte < EVEN)
        {
            if token.len() < 4 + RANDOM {
                token.push(char::from(ALPHABET[byte % ALPHABET.len()]));
            }
        }
    }
    Some(token)
}

/// One scan's input as gitleaks reads it: [`LEAD`], the input's windows,
/// each followed by a blank line and the line `board`, and a line
/// holding a fresh check token, with the line the token is on.
pub struct Checked {
    layout: Layout,
    /// From 1, in what gitleaks reads.
    line: u64,
}

/// Shows only the token's line: the bytes may hold a credential.
impl std::fmt::Debug for Checked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (formatter.debug_struct("Checked"))
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

impl Checked {
    /// `input` laid out in windows between [`LEAD`] and a fresh check
    /// token, or `None` when no token can be made.
    pub fn new(input: &[u8]) -> Option<Self> {
        let token = fresh()?;
        let mut layout = Layout::new(LEAD, input);
        let line = layout.token_line();
        layout.bytes.extend_from_slice(token.as_bytes());
        layout.bytes.push(b'\n');
        Some(Self { layout, line })
    }

    /// What gitleaks reads on stdin.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.layout.bytes
    }

    /// How long gitleaks may take to read these bytes: `least`, or
    /// [`PER_MIB`] for each MiB it reads, in proportion, when that is
    /// longer, so a large file is never refused only for its size.
    #[must_use]
    pub fn deadline(&self, least: Duration) -> Duration {
        let bytes = u128::try_from(self.layout.bytes.len()).unwrap_or(u128::MAX);
        let nanos = PER_MIB.as_nanos().saturating_mul(bytes) >> 20;
        let scaled = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
        least.max(scaled)
    }

    /// The findings of `found` in the input, each numbered as in the input
    /// and each found in more than one window kept once, or `None` when no
    /// finding is on the token's line, so gitleaks skipped the input. A
    /// finding on the lead line is numbered 0.
    #[must_use]
    pub fn found(&self, found: Vec<Reported>) -> Option<Vec<Reported>> {
        let (token, input): (Vec<Reported>, Vec<Reported>) = found
            .into_iter()
            .partition(|finding| finding.line == self.line);
        if token.is_empty() {
            return None;
        }
        let mut numbered: Vec<Reported> = (input.into_iter())
            .map(|finding| self.layout.number(finding))
            .collect();
        numbered.sort_by(|one, other| {
            let key = |found: &Reported| {
                (
                    found.line,
                    found.end_line,
                    found.start_column,
                    found.end_column,
                )
            };
            (key(one).cmp(&key(other))).then_with(|| one.rule.cmp(&other.rule))
        });
        // A finding in the bytes two windows share is reported by both,
        // and gitleaks may count its columns from 1 in one and from 2 in
        // the other.
        numbered.dedup_by(|later, kept| {
            later.rule == kept.rule
                && (later.line, later.end_line) == (kept.line, kept.end_line)
                && later.start_column.abs_diff(kept.start_column) <= 1
                && later.end_column.abs_diff(kept.end_column) <= 1
        });
        Some(numbered)
    }
}
