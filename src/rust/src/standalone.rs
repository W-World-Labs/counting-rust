// Execute the same, compile-time Counting operations against a private redb file.
// A single writer owns Lua. No request text is ever compiled or loaded as code.
use super::*;
#[path = "checkpoint.rs"]
mod checkpoint;
use checkpoint::{Changes, Memory};
use mlua::{Function, Lua, LuaSerdeExt};
use redb::ReadableDatabase;
use redb::{Database, ReadableTable, TableDefinition};
use tokio::sync::{mpsc, oneshot};

const DATA: TableDefinition<&str, &str> = TableDefinition::new("counting-v1");
type Error = Box<dyn std::error::Error>;
struct Operation {
    args: Vec<String>,
    reply: oneshot::Sender<Result<Value>>,
}
pub struct Store(mpsc::Sender<Operation>);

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
        let mut memory = Memory::open(db, dir.to_owned(), &key, strict)?;
        let (send, mut recv) = mpsc::channel::<Operation>(512);
        let (ready, start) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("counting-redb".into())
            .spawn(move || {
                let lua = Lua::new();
                let Ok(run) = prepare(&lua) else { return };
                if ready.send(()).is_err() {
                    return;
                }
                while let Some(first) = recv.blocking_recv() {
                    let mut batch = vec![first];
                    while batch.len() < 32 {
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
                    let Ok((changes, values)) = stage(
                        &memory.db,
                        &lua,
                        &run,
                        &batch,
                        &memory.pending,
                        &memory.frozen,
                    ) else {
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
        let (reply, wait) = oneshot::channel();
        self.0
            .send(Operation {
                args: args.iter().map(|s| s.to_string()).collect(),
                reply,
            })
            .await
            .map_err(|_| 503u16)?;
        wait.await.map_err(|_| 503u16)?
    }
}

fn prepare(lua: &Lua) -> mlua::Result<Function> {
    let codec = lua.create_table()?;
    codec.set(
        "encode",
        lua.create_function(|l, v: mlua::Value| Ok(l.from_value::<Value>(v)?.to_string()))?,
    )?;
    codec.set(
        "decode",
        lua.create_function(|l, s: String| {
            l.to_value(&serde_json::from_str::<Value>(&s).map_err(mlua::Error::external)?)
        })?,
    )?;
    lua.globals().set("cjson", codec)?;
    lua.load(concat!(
        include_str!("redb.lua"),
        "\n",
        include_str!("../../shared/requests.lua"),
        "\nend"
    ))
    .eval()
}

#[cfg(test)]
fn execute(
    db: &Database,
    lua: &Lua,
    run: &Function,
    batch: &[Operation],
) -> std::result::Result<Vec<Value>, Error> {
    let (changes, values) = stage(db, lua, run, batch, &Changes::new(), &Changes::new())?;
    checkpoint::apply(db, &changes, 0)?;
    Ok(values)
}

// Every operation in the batch sees earlier mutations. On failure the entire
// staging map is discarded and no journal entry or success reply is produced.
fn stage(
    db: &Database,
    lua: &Lua,
    run: &Function,
    batch: &[Operation],
    pending: &Changes,
    frozen: &Changes,
) -> std::result::Result<(Changes, Vec<Value>), Error> {
    let tx = db.begin_read()?;
    let table = tx.open_table(DATA)?;
    let mut changes = Changes::new();
    let result = lua.scope(|scope| {
        let access = scope.create_function_mut(
            |lua, (op, key, val): (String, String, Option<String>)| match op.as_str() {
                "get" => {
                    if let Some(v) = changes
                        .get(&key)
                        .or_else(|| pending.get(&key))
                        .or_else(|| frozen.get(&key))
                    {
                        return match v {
                            Some(v) => Ok(mlua::Value::String(lua.create_string(v)?)),
                            None => Ok(mlua::Value::Boolean(false)),
                        };
                    }
                    match table.get(key.as_str()).map_err(mlua::Error::external)? {
                        Some(v) => Ok(mlua::Value::String(lua.create_string(v.value())?)),
                        None => Ok(mlua::Value::Boolean(false)),
                    }
                }
                "put" | "del" => {
                    changes.insert(key, val);
                    Ok(mlua::Value::Nil)
                }
                "scan" | "due" => {
                    let due = op == "due";
                    let in_range = |s: &str| {
                        s.strip_prefix(&key)
                            .is_some_and(|field| !due || field <= val.as_deref().unwrap_or(""))
                    };
                    let mut rows = std::collections::BTreeMap::new();
                    for row in table.range(key.as_str()..).map_err(mlua::Error::external)? {
                        let (k, v) = row.map_err(mlua::Error::external)?;
                        if !in_range(k.value()) {
                            break;
                        }
                        rows.insert(k.value().to_owned(), v.value().to_owned());
                        if due && rows.len() == 16 {
                            break;
                        }
                    }
                    for layer in [frozen, pending, &changes] {
                        for (k, v) in layer.range(key.clone()..) {
                            if !in_range(k) {
                                break;
                            }
                            if let Some(v) = v {
                                rows.insert(k.clone(), v.clone());
                            } else {
                                rows.remove(k);
                            }
                        }
                    }
                    let list = lua.create_table()?;
                    for (k, v) in rows {
                        if due && list.raw_len() >= 32 {
                            break;
                        }
                        list.raw_push(&k[key.len()..])?;
                        list.raw_push(v)?;
                    }
                    Ok(mlua::Value::Table(list))
                }
                _ => Err(mlua::Error::external("unsupported storage operation")),
            },
        )?;
        batch
            .iter()
            .map(|op| {
                if op.args.is_empty() || op.args[0] == "tick" {
                    return Ok(Value::Null);
                }
                let s: String = run.call((
                    access.clone(),
                    lua.create_sequence_from(op.args.iter().map(String::as_str))?,
                    Utc::now().timestamp_millis(),
                ))?;
                serde_json::from_str(&s).map_err(mlua::Error::external)
            })
            .collect::<mlua::Result<Vec<Value>>>()
    })?;
    Ok((changes, result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use redb::backends::InMemoryBackend;
    fn op(args: &[&str]) -> Operation {
        Operation {
            args: args.iter().map(|s| s.to_string()).collect(),
            reply: oneshot::channel().0,
        }
    }
    #[test]
    fn ledger_rollover_and_atomic_failure() -> std::result::Result<(), Error> {
        let db = Database::builder().create_with_backend(InMemoryBackend::new())?;
        let lua = Lua::new();
        let run = prepare(&lua)?;
        let log = || op(&["log", "C", "page", r#"{"request_id":"abc"}"#, "{}"]);
        let tx = db.begin_write()?;
        tx.open_table(DATA)?
            .insert("vcount:r1:requests\0seq", "49999")?;
        tx.commit()?;
        assert!(execute(&db, &lua, &run, &[log(), op(&["unknown"])]).is_err());
        assert_eq!(execute(&db, &lua, &run, &[log()])?, [json!(1)]);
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
        let lua = Lua::new();
        let run = prepare(&lua)?;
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
            &lua,
            &run,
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
