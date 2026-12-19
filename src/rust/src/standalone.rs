// The writer stages each batch in Rust before journaling its mutations.
use super::*;
#[path = "checkpoint.rs"]
mod checkpoint;
use checkpoint::{Changes, Memory};
#[path = "native.rs"]
mod native;
use native::stage;
#[cfg(test)]
use redb::ReadableDatabase;
use redb::{Database, ReadableTable, TableDefinition};
use tokio::sync::{mpsc, oneshot};

const DATA: TableDefinition<&str, &str> = TableDefinition::new("counting-v1");
type Error = Box<dyn std::error::Error>;
type View = redb::ReadOnlyTable<&'static str, &'static str>;
struct Operation {
    dims: Value,
    args: Vec<String>,
    reply: oneshot::Sender<Result<Value>>,
}
pub struct Store(mpsc::Sender<Operation>);

fn batch_limit(value: Option<&str>) -> std::result::Result<u64, Error> {
    match value.unwrap_or("64").parse::<u64>() {
        Ok(mib @ 8..=64) => Ok(mib * 1024 * 1024),
        _ => Err("Expected COUNTING_REDB_BATCH_MIB between 8 and 64".into()),
    }
}

#[test]
fn batch_limit_is_bounded() {
    assert_eq!(batch_limit(None).unwrap(), 64 << 20);
    assert_eq!(batch_limit(Some("8")).unwrap(), 8 << 20);
    for bad in ["", "7", "65", "-1", "18446744073709551615"] {
        assert!(batch_limit(Some(bad)).is_err());
    }
}

impl Store {
    pub fn open(dir: &std::path::Path) -> std::result::Result<(Self, String), Error> {
        if dir.join("presence.key").try_exists()? || dir.join("redis.sock").try_exists()? {
            return Err("Use a separate Standalone directory".into());
        }
        let strict = match env::var("COUNTING_REDB_SYNC").as_deref() {
            Ok("always") => true,
            Ok("everysec") | Err(env::VarError::NotPresent) => false,
            _ => return Err("Expected COUNTING_REDB_SYNC=everysec or always".into()),
        };
        let limit = match env::var("COUNTING_REDB_BATCH_MIB") {
            Ok(value) => batch_limit(Some(&value))?,
            Err(env::VarError::NotPresent) => batch_limit(None)?,
            Err(err) => return Err(err.into()),
        };
        let path = dir.join("counting.redb");
        if !path.try_exists()?
            && (dir.join("counting.flushing").try_exists()?
                || dir.join("counting.wal").try_exists()?)
        {
            return Err("Missing counting.redb alongside journal".into());
        }
        match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = path.symlink_metadata()?;
                if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() == 0 {
                    return Err("Expected a private, nonempty counting.redb file".into());
                }
            }
            Err(e) => return Err(e.into()),
        }
        let db = Database::create(path)?;
        let tx = db.begin_write()?;
        let key = {
            let mut table = tx.open_table(DATA)?;
            let old = table.get("secret")?.map(|v| v.value().to_owned());
            match old {
                Some(s) if s.len() == 64 => s,
                None if table.first()?.is_none() => {
                    let s = id();
                    table.insert("secret", s.as_str())?;
                    s
                }
                _ => return Err("Invalid Standalone database".into()),
            }
        };
        tx.commit()?;
        let mut memory = Memory::open(db, dir.to_owned(), &key, strict, limit)?;
        let (send, mut recv) = mpsc::channel::<Operation>(512);
        let (ready, start) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("counting-redb".into())
            .spawn(move || {
                if ready.send(()).is_err() {
                    return;
                }
                while let Some(first) = recv.blocking_recv() {
                    let mut batch = vec![first];
                    while batch.len() < 64 {
                        let Ok(next) = recv.try_recv() else { break };
                        batch.push(next);
                    }
                    let urgent = batch.iter().any(|op| {
                        matches!(
                            op.args.first().map(String::as_str),
                            Some("create" | "grant" | "lock" | "issue" | "revoke" | "manage")
                        )
                    });
                    let force = batch.iter().any(|op| op.args.is_empty());
                    let Ok((changes, values)) =
                        stage(&memory.view, &batch, &memory.pending, &memory.frozen)
                    else {
                        eprintln!("Standalone batch aborted");
                        continue;
                    };
                    if memory
                        .commit(changes, urgent)
                        .and_then(|_| memory.checkpoint(force))
                        .is_err()
                    {
                        eprintln!("Standalone persistence failed. Check disk and restart.");
                        return;
                    }
                    for (op, v) in batch.into_iter().zip(values) {
                        let _ = op.reply.send(Ok(v));
                    }
                }
                if memory.checkpoint(true).is_err() {
                    eprintln!("Standalone final checkpoint failed");
                }
            })?;
        start.recv()?;
        if !strict {
            let weak = send.downgrade();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    let Some(tx) = weak.upgrade() else { break };
                    if Store(tx).store(&["tick"]).await.is_err() {
                        break;
                    }
                }
            });
        }
        Ok((Self(send), key))
    }
    pub async fn store(&self, args: &[&str]) -> Result<Value> {
        self.submit(args.iter().map(|s| s.to_string()).collect(), Value::Null)
            .await
    }
    pub async fn submit(&self, args: Vec<String>, dims: Value) -> Result<Value> {
        let (reply, wait) = oneshot::channel();
        self.0
            .send(Operation { args, dims, reply })
            .await
            .map_err(|_| 503u16)?;
        wait.await.map_err(|_| 503u16)?
    }
}

#[cfg(test)]
fn execute(db: &Database, batch: &[Operation]) -> std::result::Result<Vec<Value>, Error> {
    let (changes, values) = stage(
        &db.begin_read()?.open_table(DATA)?,
        batch,
        &Changes::new(),
        &Changes::new(),
    )?;
    checkpoint::apply(db, &changes, 0)?;
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use redb::backends::InMemoryBackend;
    fn op(args: &[&str]) -> Operation {
        Operation {
            args: args.iter().map(|s| s.to_string()).collect(),
            dims: Value::Null,
            reply: oneshot::channel().0,
        }
    }
    #[test]
    fn ledger_rollover_and_atomic_failure() -> std::result::Result<(), Error> {
        let db = Database::builder().create_with_backend(InMemoryBackend::new())?;

        let log = || op(&["log", "C", "page", r#"{"request_id":"abc"}"#, "{}"]);
        let tx = db.begin_write()?;
        tx.open_table(DATA)?
            .insert("vcount:r1:requests\0seq", "49999")?;
        tx.commit()?;
        assert!(execute(&db, &[log(), op(&["unknown"])]).is_err());
        assert_eq!(execute(&db, &[log()])?, [json!(1)]);
        let tx = db.begin_write()?;
        let table = tx.open_table(DATA)?;
        assert_eq!(
            table.get("vcount:r1:requests\0seq")?.unwrap().value(),
            "50000"
        );
        assert_eq!(
            table.get("vcount:r1:requests\u{0}0")?.unwrap().value(),
            r#"{"request_id":"abc"}"#
        );
        Ok(())
    }

    #[test]
    fn expired_grant_is_denied_even_with_a_sweep_backlog() -> std::result::Result<(), Error> {
        let db = Database::builder().create_with_backend(InMemoryBackend::new())?;

        let tx = db.begin_write()?;
        {
            let mut t = tx.open_table(DATA)?;
            t.insert("vcount:r1:reports\0demo", "private")?;
            t.insert("vcount:r1:grant:token\0", "demo")?;
            t.insert("tcount:r1:grant:token", "2")?;
            for n in 0..32 {
                t.insert(
                    format!("e0000000000000001{n}").as_str(),
                    n.to_string().as_str(),
                )?;
            }
        }
        tx.commit()?;
        let read = || op(&["report", "demo", "", "token", ""]);
        let values = execute(
            &db,
            &[
                read(),
                op(&["grant", "demo", "token"]),
                read(),
                op(&["lock", "demo", "token"]),
                read(),
            ],
        )?;
        assert_eq!(values[0]["error"], 401);
        assert_eq!(values[2]["protected"], true);
        assert_eq!(values[4]["error"], 401);
        Ok(())
    }
}
