//! What the tests read of an index view.

use std::cell::Ref;

use rusqlite::Connection;

use super::View;

impl View {
    /// The index's database connection, which tests query directly.
    pub(crate) fn connection(&self) -> Ref<'_, Connection> {
        Ref::map(self.index.borrow(), |index| &index.connection)
    }
}
