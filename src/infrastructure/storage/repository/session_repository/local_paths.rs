use std::path::Path;

use rusqlite::{Connection, params};

pub(super) fn normalize_upload_rules(transaction: &Connection, id: &str) -> rusqlite::Result<()> {
    // Normalize legacy upload rules before insert/delete so a rule
    // saved with the old verbatim prefix can still be removed.
    let legacy_paths = {
        let mut statement = transaction.prepare(
            "SELECT path FROM session_transfer_ignores WHERE session_id = ?1 AND is_upload = 1",
        )?;
        statement
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for old in legacy_paths {
        let normalized = dunce::simplified(Path::new(&old));
        if normalized != Path::new(&old) {
            transaction.execute(
                "INSERT OR IGNORE INTO session_transfer_ignores (session_id, is_upload, path) VALUES (?1, 1, ?2)",
                params![id, normalized.to_string_lossy()],
            )?;
            transaction.execute(
                "DELETE FROM session_transfer_ignores WHERE session_id = ?1 AND is_upload = 1 AND path = ?2",
                params![id, old],
            )?;
        }
    }
    Ok(())
}
