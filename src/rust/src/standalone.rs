// Execute the same, compile-time Counting operations against a private redb file.
// A single writer owns Lua. No request text is ever compiled or loaded as code.
use super::*;
use mlua::{Function, Lua, LuaSerdeExt};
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
        let path = dir.join("counting.redb");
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
                    // A failed operation aborts the entire transaction. Never acknowledge
                    // an individual write before the durable commit has succeeded.
                    match execute(&db, &lua, &run, &batch) {
                        Ok(values) => {
                            for (op, v) in batch.into_iter().zip(values) {
                                let _ = op.reply.send(Ok(v));
                            }
                        }
                        Err(_) => {
                            eprintln!("Standalone transaction failed");
                        }
                    }
                }
            })?;
        start.recv()?;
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

fn execute(
    db: &Database,
    lua: &Lua,
    run: &Function,
    batch: &[Operation],
) -> std::result::Result<Vec<Value>, Error> {
    let tx = db.begin_write()?;
    let mut table = tx.open_table(DATA)?;
    let result = lua.scope(|scope| {
        let access = scope.create_function_mut(
            |lua, (op, key, val): (String, String, Option<String>)| match op.as_str() {
                "get" => match table.get(key.as_str()).map_err(mlua::Error::external)? {
                    Some(v) => Ok(mlua::Value::String(lua.create_string(v.value())?)),
                    None => Ok(mlua::Value::Boolean(false)),
                },
                "put" => {
                    table
                        .insert(key.as_str(), val.as_deref().unwrap_or(""))
                        .map_err(mlua::Error::external)?;
                    Ok(mlua::Value::Nil)
                }
                "del" => {
                    table.remove(key.as_str()).map_err(mlua::Error::external)?;
                    Ok(mlua::Value::Nil)
                }
                "scan" | "due" => {
                    let list = lua.create_table()?;
                    for row in table.range(key.as_str()..).map_err(mlua::Error::external)? {
                        let (k, v) = row.map_err(mlua::Error::external)?;
                        let Some(field) = k.value().strip_prefix(&key) else {
                            break;
                        };
                        if op == "due"
                            && (list.raw_len() >= 32 || field > val.as_deref().unwrap_or(""))
                        {
                            break;
                        }
                        list.raw_push(field)?;
                        list.raw_push(v.value())?;
                    }
                    Ok(mlua::Value::Table(list))
                }
                _ => Err(mlua::Error::external("unsupported storage operation")),
            },
        )?;
        batch
            .iter()
            .map(|op| {
                let s: String = run.call((
                    access.clone(),
                    lua.create_sequence_from(op.args.iter().map(String::as_str))?,
                    Utc::now().timestamp_millis(),
                ))?;
                serde_json::from_str(&s).map_err(mlua::Error::external)
            })
            .collect::<mlua::Result<Vec<Value>>>()
    })?;
    drop(table);
    tx.commit()?;
    Ok(result)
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
