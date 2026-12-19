// Keep ordered authorization, counts, refs and request IDs on the coordinator.
// Only accepted visits enter the per-scope jobs. No worker writes to redb.
use super::*;

#[derive(Default)]
pub(super) struct Plan {
    pub index: usize,
    pub scopes: HashMap<String, Vec<usize>>,
}

impl Batch<'_> {
    pub(super) fn parallel(&self, batch: &[Operation]) -> Db<bool> {
        // Reads and mutations that can observe deferred fields are barriers.
        // A sweep can change any expiring field, so run that batch in order.
        if batch.len() < 8 || !self.writes.is_empty() {
            return Ok(false);
        }
        let mut pixel = false;
        for op in batch {
            match op.args.first().map(String::as_str) {
                Some("home") if op.args.len() == 6 => (),
                Some("pixel") if op.args.len() == 8 => pixel = true,
                Some("log") => (),
                _ => return Ok(false),
            }
        }
        // Initialize the shared start timestamp once on the serial path.
        Ok(!pixel || self.get("trendStart", "")?.is_some())
    }

    pub(super) fn sharded(
        mut self,
        batch: &[Operation],
        pool: &rayon_core::ThreadPool,
    ) -> Db<(Changes, Vec<Value>)> {
        self.plan = Some(Plan::default());
        let mut answers = Vec::with_capacity(batch.len());
        for (i, op) in batch.iter().enumerate() {
            self.plan.as_mut().unwrap().index = i;
            answers.push(self.run(&op.args, &op.dims)?);
        }
        let plan = self.plan.take().unwrap();
        let mut jobs = Vec::new();
        for (name, indices) in &plan.scopes {
            for visitors in [true, false] {
                jobs.push((name, indices, visitors, None));
            }
        }
        pool.in_place_scope(|s| {
            for (name, indices, visitors, result) in &mut jobs {
                let mut lane = Batch {
                    table: self.table,
                    pending: self.pending,
                    frozen: self.frozen,
                    ms: self.ms,
                    sec: self.sec,
                    writes: Changes::new(),
                    live: HashMap::new(),
                    plan: None,
                };
                s.spawn(move |_| {
                    *result = lane
                        .aggregate(name, batch, indices, *visitors)
                        .ok()
                        .map(|()| lane.writes);
                });
            }
        });
        for (_, _, _, result) in jobs {
            for (k, v) in result.ok_or("aggregation failed")? {
                if self.writes.insert(k, v).is_some() {
                    return Err("overlapping shard keys".into());
                }
            }
        }
        Ok((self.writes, answers))
    }

    fn aggregate(
        &mut self,
        scope: &str,
        batch: &[Operation],
        indices: &[usize],
        visitors: bool,
    ) -> Db<()> {
        if visitors {
            // Within a timestamp both minute counters are monotone except
            // exactly at the minute boundary. Refresh the set first, then
            // scan it once and record its final peak and history.
            let bulk = scope != "@"
                && self.ms % 60000 != 0
                && indices.len() > 1
                && indices.iter().all(|&i| !batch[i].args[5].is_empty());
            if bulk {
                let key = format!("live:{scope}");
                self.check(&key)?;
                for &i in &indices[1..] {
                    self.put(&key, &batch[i].args[5], self.ms);
                }
                self.online(scope, &batch[indices[0]].args[5], false)?;
            }
            for &i in indices {
                let op = &batch[i];
                let member = &op.args[5];
                if !member.is_empty() {
                    self.visitor(scope, op.dims["day"].as_str().unwrap_or_default(), member)?;
                }
                if scope != "@" && !bulk {
                    self.online(scope, member, false)?;
                }
            }
        } else {
            // Only fold adjacent equal dimensions. Bucket replacement and
            // admission at ASN / locality limits depend on arrival order.
            for run in indices.chunk_by(|&a, &b| batch[a].dims == batch[b].dims) {
                self.metrics_by(scope, &batch[run[0]].dims, run.len() as i64)?;
            }
        }
        Ok(())
    }
}
