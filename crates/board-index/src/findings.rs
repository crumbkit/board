//! The findings each plugin's check last returned (docs/plugins.md,
//! Checks), and the entries whose paths and blobs key them.

use crate::open::IndexError;
use crate::store::View;

/// The table that keeps them, which `board query` cannot read.
pub(crate) const FINDINGS_TABLE: &str = "plugin_findings";

impl View {
    /// The source, path and blob of each entry whose record type is one of
    /// `types`, by source then path.
    pub fn typed_entries(
        &self,
        types: &[&str],
    ) -> Result<Vec<(String, String, Option<String>)>, IndexError> {
        let types = serde_json::Value::from(types).to_string();
        let index = self.index.borrow();
        let mut statement = index.connection.prepare_cached(
            "SELECT source, path, blob FROM temp.entries
             WHERE type IN (SELECT value FROM json_each(?1))
             ORDER BY source, path",
        )?;
        let rows =
            statement.query_map([types], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The findings kept for `plugin` at `version` under `digest`, or
    /// `None` when the index keeps none for them.
    pub fn kept_findings(
        &self,
        plugin: &str,
        version: &str,
        digest: &str,
    ) -> Result<Option<String>, IndexError> {
        let index = self.index.borrow();
        let mut statement = index.connection.prepare_cached(
            "SELECT findings FROM main.plugin_findings
             WHERE plugin = ?1 AND version = ?2 AND digest = ?3",
        )?;
        let mut rows = statement.query([plugin, version, digest])?;
        Ok(match rows.next()? {
            Some(row) => Some(row.get(0)?),
            None => None,
        })
    }

    /// Keeps `findings` for `plugin` at `version` under `digest`, in place
    /// of any the index kept for it.
    pub fn keep_findings(
        &self,
        plugin: &str,
        version: &str,
        digest: &str,
        findings: &str,
    ) -> Result<(), IndexError> {
        let index = self.index.borrow();
        index.connection.execute(
            "INSERT INTO main.plugin_findings (plugin, version, digest, findings)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (plugin) DO UPDATE SET
                 version = excluded.version,
                 digest = excluded.digest,
                 findings = excluded.findings",
            [plugin, version, digest, findings],
        )?;
        Ok(())
    }
}
