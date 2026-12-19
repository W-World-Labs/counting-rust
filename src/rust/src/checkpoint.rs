// Single writer. Absolute values (including tombstones) make replay idempotent.
// Each acknowledged asynchronous batch has one complete authenticated WAL frame.
use super::*;
use redb::ReadableDatabase;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    os::unix::fs::MetadataExt,
    thread::JoinHandle,
};
pub(super) type Changes = BTreeMap<String, Option<String>>;
type Check<T> = std::result::Result<T, Error>;
const WAL: &str = "counting.wal";
const FLUSHING: &str = "counting.flushing";

fn private_file(path: &std::path::Path) -> Check<File> {
    if let Ok(m) = path.symlink_metadata()
        && (!m.is_file() || m.nlink() != 1 || m.permissions().mode() & 0o077 != 0)
    {
        return Err("Unsafe Standalone journal".into());
    }
    Ok(fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)?)
}

pub(super) fn apply(db: &Database, changes: &Changes, seq: u64) -> Check<()> {
    let tx = db.begin_write()?;
    {
        let mut table = tx.open_table(DATA)?;
        for (key, value) in changes {
            if let Some(v) = value {
                table.insert(key.as_str(), v.as_str())?;
            } else {
                table.remove(key.as_str())?;
            }
        }
        table.insert("checkpoint", seq.to_string().as_str())?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) struct Memory {
    db: Arc<Database>,
    pub view: View,
    dir: PathBuf,
    mac: Hmac<Sha256>,
    seq: u64,
    pub pending: Changes,
    pub frozen: Arc<Changes>,
    worker: Option<JoinHandle<bool>>,
    journal: File,
    bytes: u64,
    limit: u64,
    frame: Vec<u8>,
    strict: bool,
    last: Instant,
}
impl Memory {
    pub fn open(db: Database, dir: PathBuf, secret: &str, strict: bool, limit: u64) -> Check<Self> {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())?;
        mac.update(b"counting-wal-v1\0");
        let tx = db.begin_read()?;
        let mut seq = tx
            .open_table(DATA)?
            .get("checkpoint")?
            .map(|v| v.value().parse::<u64>())
            .transpose()?
            .unwrap_or_default();
        drop(tx);
        for name in [FLUSHING, WAL] {
            let path = dir.join(name);
            if !path.try_exists()? {
                continue;
            }
            let mut reader = BufReader::new(private_file(&path)?);
            let mut changes = Changes::new();
            let mut line = Vec::new();
            loop {
                line.clear();
                if reader.read_until(b'\n', &mut line)? == 0 {
                    break;
                }
                // A short final write could not have been acknowledged.
                if line.pop() != Some(b'\n') {
                    break;
                }
                let (tag, body) = line.split_at_checked(64).ok_or("Invalid journal frame")?;
                let mut check = mac.clone();
                check.update(body);
                check
                    .verify_slice(&hex::decode(tag)?)
                    .map_err(|_| "Invalid journal signature")?;
                let (id, delta): (u64, Changes) = serde_json::from_slice(body)?;
                if id <= seq {
                    continue;
                }
                if id != seq + 1 {
                    return Err("Journal sequence gap".into());
                }
                changes.extend(delta);
                seq = id;
            }
            if !changes.is_empty() {
                apply(&db, &changes, seq)?;
            }
            fs::remove_file(path)?;
        }
        let journal = private_file(&dir.join(WAL))?;
        Ok(Self {
            view: db.begin_read()?.open_table(DATA)?,
            db: Arc::new(db),
            dir,
            mac,
            seq,
            pending: Changes::new(),
            frozen: Arc::default(),
            worker: None,
            journal,
            bytes: 0,
            limit,
            frame: Vec::new(),
            strict,
            last: Instant::now(),
        })
    }

    fn join(&mut self) -> Check<()> {
        if let Some(worker) = self.worker.take() {
            if !matches!(worker.join(), Ok(true)) {
                return Err("Standalone checkpoint failed".into());
            }
            self.view = self.db.begin_read()?.open_table(DATA)?;
            self.frozen = Arc::default();
        }
        Ok(())
    }

    // Rotate once a second (or earlier at the memory limit). Keep the frozen
    // layer visible to reads while the other thread commits it to redb.
    pub fn checkpoint(&mut self, force: bool) -> Check<()> {
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            self.join()?;
        }
        if !force && self.bytes < self.limit && self.last.elapsed() < Duration::from_secs(1) {
            return Ok(());
        }
        self.join()?;
        if self.pending.is_empty() {
            return Ok(());
        }
        let path = self.dir.join(FLUSHING);
        fs::rename(self.dir.join(WAL), &path)?;
        let journal = std::mem::replace(&mut self.journal, private_file(&self.dir.join(WAL))?);
        self.bytes = 0;
        self.last = Instant::now();
        self.frozen = Arc::new(std::mem::take(&mut self.pending));
        let changes = self.frozen.clone();
        let db = self.db.clone();
        let seq = self.seq;
        self.worker = Some(
            std::thread::Builder::new()
                .name("counting-checkpoint".into())
                .spawn(move || {
                    journal.sync_all().is_ok()
                        && apply(&db, &changes, seq).is_ok()
                        && fs::remove_file(path).is_ok()
                })?,
        );
        if force {
            self.join()?;
        }
        Ok(())
    }
    pub fn commit(&mut self, changes: Changes, urgent: bool) -> Check<()> {
        if changes.is_empty() {
            return Ok(());
        }
        if self.strict || urgent {
            self.checkpoint(true)?;
            self.seq += 1;
            apply(&self.db, &changes, self.seq)?;
            self.view = self.db.begin_read()?.open_table(DATA)?;
            return Ok(());
        }
        self.seq += 1;
        let frame = &mut self.frame;
        frame.resize(64, 0);
        serde_json::to_writer(&mut *frame, &(self.seq, &changes))?;
        let (tag, body) = frame.split_at_mut(64);
        let mut mac = self.mac.clone();
        mac.update(body);
        hex::encode_to_slice(mac.finalize().into_bytes(), tag)?;
        frame.push(b'\n');
        self.journal.write_all(frame)?;
        self.bytes += frame.len() as u64;
        self.pending.extend(changes);
        // The writer checks for rotation once per batch, including idle ticks.
        Ok(())
    }
}
