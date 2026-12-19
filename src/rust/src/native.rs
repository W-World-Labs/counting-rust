// The layout is shared with existing standalone databases and recovery journals.
// Fields use NUL separators. All reads include this batch and both memory layers.
use super::*;
use std::collections::BTreeMap;
#[path = "reports.rs"]
mod reports;
#[path = "shards.rs"]
mod shards;
#[path = "traffic.rs"]
mod traffic;
type Db<T> = std::result::Result<T, Error>;
type Rows = BTreeMap<String, String>;
struct Batch<'a> {
    table: &'a View,
    pending: &'a Changes,
    frozen: &'a Changes,
    writes: Changes,
    // All operations in one staged batch share a timestamp. Cache counts only
    // for pixel scopes, never the separately managed multi-tab homepage.
    live: HashMap<String, (usize, usize)>,
    plan: Option<shards::Plan>,
    ms: i64,
    sec: i64,
}

pub(super) fn stage(
    table: &View,
    batch: &[Operation],
    pending: &Changes,
    frozen: &Changes,
    pool: Option<&rayon_core::ThreadPool>,
) -> Db<(Changes, Vec<Value>)> {
    let ms = Utc::now().timestamp_millis();
    let mut b = Batch {
        table,
        pending,
        frozen,
        writes: Changes::new(),
        live: HashMap::new(),
        plan: None,
        ms,
        sec: ms / 1000,
    };
    b.sweep()?;
    if let Some(pool) = pool
        && b.parallel(batch)?
    {
        return b.sharded(batch, pool);
    }
    let mut answers = Vec::with_capacity(batch.len());
    for op in batch {
        answers.push(b.run(&op.args, &op.dims)?);
    }
    Ok((b.writes, answers))
}

fn field(key: &str, name: &str) -> String {
    let mut s = String::with_capacity(11 + key.len() + name.len());
    s.push_str("vcount:r1:");
    s.push_str(key);
    s.push('\0');
    s.push_str(name);
    s
}

impl Batch<'_> {
    fn lookup(&self, key: &str) -> Db<Option<String>> {
        if let Some(value) = self
            .writes
            .get(key)
            .or_else(|| self.pending.get(key))
            .or_else(|| self.frozen.get(key))
        {
            return Ok(value.clone());
        }
        Ok(self.table.get(key)?.map(|v| v.value().to_owned()))
    }
    fn get(&self, key: &str, name: &str) -> Db<Option<String>> {
        self.lookup(&field(key, name))
    }
    fn put(&mut self, key: &str, name: &str, v: impl ToString) {
        self.writes.insert(field(key, name), Some(v.to_string()));
    }
    fn delete(&mut self, key: &str, name: &str) {
        self.writes.insert(field(key, name), None);
    }
    fn num(&self, key: &str, name: &str) -> Db<i64> {
        Ok(self
            .get(key, name)?
            .map(|s| s.parse())
            .transpose()?
            .unwrap_or(0))
    }
    fn inc(&mut self, key: &str, name: &str) -> Db<i64> {
        self.add(key, name, 1)
    }
    fn add(&mut self, key: &str, name: &str, weight: i64) -> Db<i64> {
        let k = field(key, name);
        if let Some(Some(value)) = self.writes.get_mut(&k) {
            use std::fmt::Write;
            let next = value
                .parse::<i64>()?
                .checked_add(weight)
                .ok_or("counter overflow")?;
            value.clear();
            write!(value, "{next}")?;
            return Ok(next);
        }
        let old = self
            .lookup(&k)?
            .map(|s| s.parse::<i64>())
            .transpose()?
            .unwrap_or(0);
        let n = old.checked_add(weight).ok_or("counter overflow")?;
        self.writes.insert(k, Some(n.to_string()));
        Ok(n)
    }
    fn scan(&self, prefix: &str, end: Option<&str>) -> Db<Rows> {
        let mut out = Rows::new();
        let matches = |s: &str| s.starts_with(prefix) && end.is_none_or(|lim| s < lim);
        for pair in self.table.range(prefix..)? {
            let (k, v) = pair?;
            if !matches(k.value()) {
                break;
            }
            out.insert(k.value()[prefix.len()..].to_owned(), v.value().to_owned());
            if end.is_some() && out.len() >= 16 {
                break;
            }
        }
        for layer in [self.frozen, self.pending, &self.writes] {
            for (key, value) in layer.range::<str, _>((
                std::ops::Bound::Included(prefix),
                std::ops::Bound::Unbounded,
            )) {
                if !matches(key) {
                    break;
                }
                let name = &key[prefix.len()..];
                if let Some(v) = value {
                    out.insert(name.to_owned(), v.clone());
                } else {
                    out.remove(name);
                }
            }
        }
        Ok(out)
    }
    fn rows(&self, k: &str) -> Db<Rows> {
        self.scan(&field(k, ""), None)
    }
    fn flat(&self, k: &str) -> Db<Vec<String>> {
        Ok(self
            .rows(k)?
            .into_iter()
            .flat_map(|(a, b)| [a, b])
            .collect())
    }

    // Sweeping is bounded. Keys with deadlines also check expiry at use time,
    // so a backlog cannot extend grants, samples, presence or rate limits.
    fn sweep(&mut self) -> Db<()> {
        for (suffix, full) in self
            .scan("e", Some(&format!("e{:016}", self.sec + 1)))?
            .into_iter()
            .take(16)
        {
            self.writes.insert(format!("e{suffix}"), None);
            if let Some(key) = full.strip_prefix("count:r1:") {
                self.check(key)?;
            }
        }
        Ok(())
    }
    fn deadline(&self, k: &str) -> Db<Option<i64>> {
        Ok(self
            .lookup(&format!("tcount:r1:{k}"))?
            .map(|x| x.parse())
            .transpose()?)
    }
    fn erase(&mut self, k: &str, old: i64) -> Db<()> {
        for name in self.rows(k)?.keys() {
            self.delete(k, name);
        }
        self.writes.insert(format!("tcount:r1:{k}"), None);
        self.writes.insert(format!("e{old:016}count:r1:{k}"), None);
        Ok(())
    }
    fn check(&mut self, k: &str) -> Db<Option<i64>> {
        let old = self.deadline(k)?;
        if let Some(t) = old
            && t <= self.sec
        {
            self.erase(k, t)?;
            return Ok(None);
        }
        Ok(old)
    }
    fn expire(&mut self, k: &str, ttl: i64, old: Option<i64>) {
        let t = self.sec + ttl;
        if old == Some(t) {
            return;
        }
        if let Some(prev) = old {
            self.writes.insert(format!("e{prev:016}count:r1:{k}"), None);
        }
        self.writes
            .insert(format!("tcount:r1:{k}"), Some(t.to_string()));
        self.writes.insert(
            format!("e{t:016}count:r1:{k}"),
            Some(format!("count:r1:{k}")),
        );
    }
    fn limited(&mut self, key: &str, ttl: i64) -> Db<i64> {
        let old = self.check(key)?;
        let n = self.inc(key, "")?;
        if n == 1 {
            self.expire(key, ttl, old);
        }
        Ok(n)
    }
    fn total(&self, k: &str) -> Db<i64> {
        self.num("counts", k)
    }
    fn private(&self, k: &str) -> Db<bool> {
        Ok(self.get("reports", k)?.is_some_and(|v| !v.is_empty()))
    }
    fn granted(&mut self, k: &str, token: &str) -> Db<bool> {
        let key = format!("grant:{token}");
        Ok(self.check(&key)?.is_some() && self.get(&key, "")?.as_deref() == Some(k))
    }
    fn run(&mut self, args: &[String], dims: &Value) -> Db<Value> {
        let mut it = args.iter().map(String::as_str);
        let mut arg = || it.next().unwrap_or_default();
        let (op, k, a, b, d, e) = (arg(), arg(), arg(), arg(), arg(), arg());
        Ok(match op {
            "" | "tick" => Value::Null,
            "log" => {
                self.record(k, a, b, d)?;
                json!(1)
            }
            "home" => {
                self.bump("@", dims, e)?;
                self.record(k, a, b, d)?;
                json!(1)
            }
            "pixel" => self.pixel(args, dims)?,
            "snapshot" => json!({"count":self.total("@")?,"rows":self.flat("groups:@")?}),
            "read" => json!(self.total("@")?),
            "profile" => {
                let key = format!("perf:{k}:{a}");
                self.check(&key)?;
                let n = self.num(&key, "seq")?;
                let mut out = Vec::new();
                for i in 0..n.min(256) {
                    if let Some(entry) = self.get(&key, &((n - i) % 256).to_string())? {
                        out.push(entry)
                    }
                }
                json!(out)
            }
            "rates" => {
                let mut rates = json!({});
                for stack in ["A", "B", "C"] {
                    let mut n = 0;
                    for i in 1..=6 {
                        n += self.num(&format!("rate:{stack}:{}", self.sec / 10 - i), "")?;
                    }
                    rates[stack] = json!(n);
                }
                rates
            }
            "limit" => json!(self.limited(&format!("limit:{k}"), 301)?),
            "digest" => json!(self.get("reports", k)?.unwrap_or_default()),
            "create" => {
                if self.total(k)? > 0 || self.get("reports", k)?.is_some() {
                    json!(0)
                } else {
                    self.put("reports", k, a);
                    json!(1)
                }
            }
            "grant" => {
                let key = format!("grant:{a}");
                let old = self.check(&key)?;
                self.put(&key, "", k);
                self.expire(&key, 1800, old);
                json!(1)
            }
            "lock" => {
                let key = format!("grant:{a}");
                if let Some(t) = self.check(&key)?
                    && self.get(&key, "")?.as_deref() == Some(k)
                {
                    self.erase(&key, t)?;
                }
                json!(1)
            }
            "issue" | "revoke" | "sample" => {
                if !self.private(k)? || !self.granted(k, a)? {
                    return Ok(if op == "sample" {
                        json!({"error":403})
                    } else {
                        json!(403)
                    });
                }
                if op == "sample" {
                    return self.sample(k, b);
                }
                if op == "issue" {
                    self.put("telemetry", k, b)
                } else {
                    self.delete("telemetry", k)
                }
                json!(200)
            }
            "event" => self.event(k, a, b, d, e)?,
            "manage" => self.manage(k, a, b, d)?,
            "visible" => self.visible(k, a, b)?,
            "pulse" => self.online("@", k, true)?,
            "card" => self.card(k, a)?,
            "live" | "report" => self.report(k, a, b, d, op == "live")?,
            _ => return Err("Unknown operation".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redb::backends::InMemoryBackend;

    fn with_batch(test: impl FnOnce(&mut Batch<'_>) -> Db<()>) -> Db<()> {
        let db = Database::builder().create_with_backend(InMemoryBackend::new())?;
        let tx = db.begin_write()?;
        tx.open_table(DATA)?;
        tx.commit()?;
        let table = db.begin_read()?.open_table(DATA)?;
        let empty = Changes::new();
        let mut batch = Batch {
            table: &table,
            pending: &empty,
            frozen: &empty,
            writes: Changes::new(),
            live: HashMap::new(),
            plan: None,
            ms: 1800000000123,
            sec: 1800000000,
        };
        test(&mut batch)
    }
    fn invoke(batch: &mut Batch<'_>, args: &[&str]) -> Db<Value> {
        batch.run(
            &args.iter().map(|x| x.to_string()).collect::<Vec<_>>(),
            &json!({
                "hour":"08","day":"2026-10-08","weekday":"4","traffic":"bot","asn":"AS1 demo",
                "locality":"US|Region|Town","country":"US","access":"mobile","exit":"none"
            }),
        )
    }
    #[test]
    fn pixel_scopes_privacy_uv_and_rejections() -> Db<()> {
        with_batch(|b| {
            let pixel = [
                "pixel",
                "C",
                "image:p:~example.org",
                "{}",
                "{}",
                "010203040506",
                "docs",
                "guard",
            ];
            let report = ["report", "p", "example.org", "", "docs"];
            for _ in 0..2 {
                assert_eq!(invoke(b, &pixel)?, 200);
            }
            assert_eq!(invoke(b, &report)?["error"], 404);
            assert!(b.metrics("p")?["place"].get("US|Region|Town").is_none());
            assert_eq!(invoke(b, &pixel)?, 200);
            let r = invoke(b, &report)?;
            assert_eq!(r["count"], 3);
            assert_eq!(r["points"], json!([["docs", 3, 1, 1]]));
            assert_eq!(r["refs"], json!([["example.org", 3]]));
            let live = invoke(b, &["live", "p", "example.org", "", "docs"])?;
            let m = &live["insights"];
            assert_eq!(m["history"]["2026-10-08"], json!([3, 3]));
            assert_eq!(m["place"]["US|Region|Town"], 3);
            assert_eq!(m["networks"], json!(["AS1 demo", "3"]));
            assert_eq!(m["dayUV"], 1);
            assert_eq!(live["peak"], 1);
            assert_eq!(invoke(b, &["create", "p", "secret"])?, 0);
            assert_eq!(invoke(b, &["create", "q", "secret"])?, 1);
            let private = [
                "pixel",
                "C",
                "image:q:~none",
                "{}",
                "{}",
                "010203040506",
                "docs",
                "guard",
            ];
            assert_eq!(invoke(b, &private)?, 404);
            assert_eq!(invoke(b, &["manage", "q", "docs", "", "add"])?, 401);
            invoke(b, &["grant", "q", "token"])?;
            assert_eq!(invoke(b, &["manage", "q", "docs", "token", "add"])?, 200);
            assert_eq!(invoke(b, &["manage", "q", "docs", "token", "pause"])?, 200);
            assert_eq!(invoke(b, &private)?, 410);
            let entry: Value = serde_json::from_str(&b.get("requests", "5")?.unwrap())?;
            assert_eq!(entry["status"], 410);
            assert_eq!(entry["bytes"], 0);
            assert_eq!(b.total("q")?, 0);
            assert_eq!(b.num("requests", "seq")?, 5);
            Ok(())
        })
    }

    #[test]
    fn pixel_counts_match_fresh_scans_within_batch() -> Db<()> {
        with_batch(|b| {
            b.put("live:x", "expired", b.ms - 60000);
            b.put("live:x", "previous", b.ms - 5000);
            for (member, n, next) in [("a", 2, 1), ("a", 2, 1), ("previous", 2, 2), ("b", 3, 3)] {
                b.online("x", member, false)?;
                assert_eq!(b.live["x"], (n, next));
                assert_eq!(b.online("x", "", true)?["online"], n);
            }
            b.online("y", "a", false)?;
            assert_eq!(b.live["y"], (1, 1));
            assert_eq!(b.online("x", "", true)?["peak"], 3);
            Ok(())
        })
    }
    #[test]
    fn visible_tabs_and_expiring_telemetry() -> Db<()> {
        with_batch(|b| {
            let pulse = ["visible", "id", "a", "pulse"];
            assert_eq!(invoke(b, &pulse)?["online"], 1);
            assert_eq!(invoke(b, &["visible", "id", "b", "pulse"])?["online"], 1);
            invoke(b, &["visible", "id", "a", "leave"])?;
            assert_eq!(invoke(b, &pulse)?["online"], 1);
            invoke(b, &["visible", "id", "b", "leave"])?;
            assert_eq!(invoke(b, &pulse)?["online"], 0);
            invoke(b, &["create", "p", "hash"])?;
            invoke(b, &["grant", "p", "cookie"])?;
            invoke(b, &["issue", "p", "cookie", "token"])?;
            let event = [
                "event",
                "p",
                "token",
                "timeout",
                "client",
                r#"{"message":"safe"}"#,
            ];
            for _ in 0..30 {
                assert_eq!(invoke(b, &event)?, 202);
            }
            assert_eq!(invoke(b, &event)?, 429);
            assert_eq!(
                invoke(b, &["sample", "p", "cookie", "timeout"])?["message"],
                "safe"
            );
            assert_eq!(invoke(b, &["revoke", "p", "cookie"])?, 200);
            assert_eq!(invoke(b, &event)?, 403);
            b.sec += 604801;
            b.ms += 604801000;
            assert_eq!(
                invoke(b, &["sample", "p", "cookie", "timeout"])?["error"],
                403
            );
            invoke(b, &["grant", "p", "cookie"])?;
            assert_eq!(
                invoke(b, &["sample", "p", "cookie", "timeout"])?["error"],
                404
            );
            assert_eq!(
                invoke(b, &["report", "p", "", "cookie", ""])?["telemetry"]["groups"][0][1],
                30
            );
            Ok(())
        })
    }
    #[test]
    fn shards_preserve_order_and_every_field() -> Db<()> {
        with_batch(|b| {
            b.put("trendStart", "", b.ms - 1);
            b.put("points:p", "off", "0");
            b.put("v2:p", "areaFields", 1023);
            b.put("live:p", "expired", b.ms - 60124);
            b.put("live:p", "previous", b.ms - 5000);
            b.put("live:p", "00312345678", b.ms - 1000);
            b.put("requests", "seq", 49990);
            b.put("perf:C:image", "seq", 250);
            for i in 0..511 {
                b.put("as:p", &i.to_string(), 1);
            }
            let base = std::mem::take(&mut b.writes);
            let fresh = || Batch {
                table: b.table,
                pending: &base,
                frozen: b.frozen,
                writes: Changes::new(),
                live: HashMap::new(),
                plan: None,
                ms: b.ms,
                sec: b.sec,
            };
            let pool = rayon_core::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()?;
            let mut ops = Vec::new();
            for i in 0..64 {
                let mut args = match i % 11 {
                    0 => vec!["home", "C", "page", "{}", "{}", ""],
                    1 => vec![
                        "pixel",
                        "C",
                        "image:p:~none",
                        "{}",
                        "{}",
                        "",
                        "off",
                        "guard",
                    ],
                    2 => vec![
                        "pixel",
                        "C",
                        "image:p:~test",
                        "{}",
                        "{}",
                        "",
                        "docs",
                        "guard",
                    ],
                    _ => vec!["pixel", "C", "image:p:~none", "{}", "{}", "", "", "guard"],
                }
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
                args[3] = json!({"n":i}).to_string();
                args[4] = args[3].clone();
                args[5] = format!("{:03x}12345678", i % 17);
                let dims = json!({"hour":"08","day":"2026-10-08","weekday":"4","traffic":if i<32 {"bot"} else {"human"},"asn":format!("AS{}",i/16),"locality":"US|Region|Town","country":"US","access":"mobile","exit":"none"});
                ops.push(Operation {
                    args,
                    dims,
                    reply: oneshot::channel().0,
                });
            }
            assert!(fresh().parallel(&ops)?);
            for offset in [0, 123] {
                let mut serial = fresh();
                let mut parallel = fresh();
                serial.ms -= offset;
                parallel.ms -= offset;
                let answers = ops
                    .iter()
                    .map(|op| serial.run(&op.args, &op.dims))
                    .collect::<Db<Vec<_>>>()?;
                let (writes, values) = parallel.sharded(&ops, &pool)?;
                assert_eq!(answers, values);
                assert_eq!(serial.writes, writes);
            }
            ops[7].args[5] = "bad".into();
            assert!(fresh().sharded(&ops, &pool).is_err());
            ops[7].args = vec!["read".into()];
            assert!(!fresh().parallel(&ops)?);
            Ok(())
        })
    }
}
