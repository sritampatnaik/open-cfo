use crate::{Error, Result, Statement, digest};
use rusqlite::{Connection, OptionalExtension, params};
use std::{fs, path::Path};

pub struct Store(pub(crate) Connection);

impl Store {
    pub fn local() -> Result<Self> {
        let directory = dirs::data_local_dir()
            .ok_or(Error::Invalid("No local application data directory."))?
            .join("OpenCFO");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&directory)?;
        Self::open(directory.join("ledger.sqlite"))
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open(path)?;
        // Match the original Mac schema, including the BLOB type of the
        // lowercase hex digest and the JSON payload. No migration or PDF copy.
        connection.execute_batch(
            "PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS portfolio (
                 id INTEGER PRIMARY KEY CHECK(id = 1),
                 data BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS statements (
                 digest BLOB NOT NULL PRIMARY KEY,
                 ledger BLOB NOT NULL,
                 document BLOB NOT NULL
             );",
        )?;
        Ok(Self(connection))
    }

    pub fn all(&self) -> Result<Vec<Statement>> {
        let mut query = self
            .0
            .prepare("SELECT ledger FROM statements ORDER BY rowid DESC")?;
        let rows = query.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        rows.map(|row| Ok(serde_json::from_slice(&row?)?)).collect()
    }

    pub fn insert(&self, statement: &Statement, pdf: &[u8]) -> Result<()> {
        if let Some(message) = statement.validation_error() {
            return Err(Error::Invalid(message));
        }
        if pdf.is_empty() || statement.id != digest(pdf) {
            return Err(Error::Invalid(
                "The PDF changed during review. Import it again.",
            ));
        }
        let inserted = self.0.execute(
            "INSERT INTO statements (digest, ledger, document) VALUES (?, ?, ?) ON CONFLICT(digest) DO NOTHING",
            params![statement.id.as_bytes(), serde_json::to_vec(statement)?, pdf],
        )?;
        if inserted == 0 {
            return Err(Error::Duplicate);
        }
        Ok(())
    }

    pub fn update(&self, statement: &Statement) -> Result<()> {
        if let Some(message) = statement.validation_error() {
            return Err(Error::Invalid(message));
        }
        let changed = self.0.execute(
            "UPDATE statements SET ledger = ? WHERE digest = ?",
            params![serde_json::to_vec(statement)?, statement.id.as_bytes()],
        )?;
        if changed == 0 {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub fn document(&self, id: &str) -> Result<Vec<u8>> {
        self.0
            .query_row(
                "SELECT document FROM statements WHERE digest = ?",
                [id.as_bytes()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        if self
            .0
            .execute("DELETE FROM statements WHERE digest = ?", [id.as_bytes()])?
            == 0
        {
            return Err(Error::Missing);
        }
        Ok(())
    }
}
