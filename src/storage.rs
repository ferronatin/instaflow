use std::{io::Result, path::PathBuf};
/// Blocking operations called on the Tokio blocking pool. A successful commit must be durable.
pub trait Storage: Send + Sync + 'static {
    fn load(&self) -> Result<Option<Vec<u8>>>;
    fn commit(&self, bytes: &[u8]) -> Result<()>;
}
pub struct FileStorage(pub PathBuf);
impl Storage for FileStorage {
    fn load(&self) -> Result<Option<Vec<u8>>> {
        match std::fs::read(&self.0) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn commit(&self, bytes: &[u8]) -> Result<()> {
        let p = &self.0;
        use std::io::Write;
        let tmp = p.with_extension("state.tmp");
        if tmp == *p {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(tmp, p)?;
        #[cfg(unix)]
        std::fs::File::open(
            p.canonicalize()?
                .parent()
                .ok_or(std::io::ErrorKind::InvalidInput)?,
        )?
        .sync_all()?;
        Ok(())
    }
}
#[cfg(feature = "sqlite")]
pub struct SqliteStorage(pub PathBuf);
#[cfg(feature = "sqlite")]
impl SqliteStorage {
    fn db(&self) -> Result<rusqlite::Connection> {
        let db = rusqlite::Connection::open(&self.0).map_err(std::io::Error::other)?;
        db.execute_batch("PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS snapshot(id INTEGER PRIMARY KEY CHECK(id=1), data BLOB NOT NULL);").map_err(std::io::Error::other)?;
        Ok(db)
    }
}
#[cfg(feature = "sqlite")]
impl Storage for SqliteStorage {
    fn load(&self) -> Result<Option<Vec<u8>>> {
        use rusqlite::OptionalExtension;
        self.db()?
            .query_row("SELECT data FROM snapshot WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(std::io::Error::other)
    }
    fn commit(&self, bytes: &[u8]) -> Result<()> {
        self.db()?.execute("INSERT INTO snapshot(id,data) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET data=excluded.data",[bytes]).map_err(std::io::Error::other)?;
        Ok(())
    }
}
