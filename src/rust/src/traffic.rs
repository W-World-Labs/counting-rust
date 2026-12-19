use super::*;

impl Batch<'_> {
    fn trace(&mut self, stack: &str, kind: &str, trace: &str) -> Db<()> {
        let k = format!("perf:{stack}:{kind}");
        // A trace series touched earlier in this traffic-only batch
        // already has the same expiry. Still write every sample in order.
        let refresh = self.plan.is_none() || !self.writes.contains_key(&field(&k, "seq"));
        if refresh {
            let old = self.check(&k)?;
            self.expire(&k, 604800, old);
        }
        let slot = self.inc(&k, "seq")? % 256;
        self.put(&k, &slot.to_string(), trace);
        Ok(())
    }
    pub(super) fn record(&mut self, stack: &str, kind: &str, log: &str, trace: &str) -> Db<()> {
        let slot = self.inc("requests", "seq")? % 50000;
        self.put("requests", &slot.to_string(), log);
        self.limited(&format!("rate:{stack}:{}", self.sec / 10), 90)?;
        if let Some((name, _)) = kind.split_once(":~")
            && name.starts_with("image:")
        {
            self.trace(stack, name, trace)?;
            self.trace(stack, "image", trace)
        } else {
            self.trace(stack, kind, trace)
        }
    }
    // Keep the 2.x sparse HyperLogLog layout and keyed visitor hashes.
    pub(super) fn visitor(&mut self, scope: &str, day: &str, member: &str) -> Db<()> {
        let register =
            (usize::from_str_radix(member.get(..3).ok_or("short hash")?, 16)? % 1024).to_string();
        let rank = 1 + u32::from_str_radix(member.get(3..11).ok_or("short hash")?, 16)?
            .leading_zeros() as i64;
        let all = format!("uv:{scope}");
        let today = format!("today:{scope}:{day}");
        if self.check(&today)?.is_none() {
            self.expire(&today, 172800, None)
        }
        for k in [all, today] {
            if self.num(&k, &register)? < rank {
                self.put(&k, &register, rank);
            }
        }
        Ok(())
    }
    fn bucket(&mut self, k: &str, slot: &str, label: &str, automatic: i64, weight: i64) -> Db<()> {
        let raw = self.get(k, slot)?.unwrap_or_default();
        let mut parts = raw.split('|');
        let (n, bots) = if parts.next() == Some(label) {
            (
                parts.next().ok_or("bucket")?.parse::<i64>()?,
                parts.next().ok_or("bucket")?.parse::<i64>()?,
            )
        } else {
            (0, 0)
        };
        self.put(
            k,
            slot,
            format!(
                "{label}|{}|{}",
                n.checked_add(weight).ok_or("bucket overflow")?,
                bots.checked_add(automatic * weight)
                    .ok_or("bucket overflow")?
            ),
        );
        Ok(())
    }
    pub(super) fn bump(&mut self, scope: &str, dims: &Value, member: &str) -> Db<()> {
        self.inc("counts", scope)?;
        if let Some(plan) = &mut self.plan {
            plan.scopes
                .entry(scope.to_owned())
                .or_default()
                .push(plan.index);
            return Ok(());
        }
        self.metrics_by(scope, dims, 1)?;
        if !member.is_empty() {
            self.visitor(scope, dims["day"].as_str().unwrap_or_default(), member)?;
        }
        if scope != "@" {
            self.online(scope, member, false)?;
        }
        Ok(())
    }
    pub(super) fn metrics_by(&mut self, scope: &str, dims: &Value, weight: i64) -> Db<()> {
        let groups = format!("groups:{scope}");
        for (label, v) in dims.as_object().ok_or("missing dimensions")? {
            if !matches!(label.as_str(), "locality" | "asn" | "access" | "exit") {
                self.add(
                    &groups,
                    &format!("{label}|{}", v.as_str().ok_or("invalid dimension")?),
                    weight,
                )?;
            }
        }
        let dim = |k: &str| dims[k].as_str().unwrap_or_default();
        let key = format!("v2:{scope}");
        let k = key.as_str();
        if self.add(k, "pv", weight)? == weight {
            self.put(k, "start", self.sec);
        }
        self.add(k, "networkPV", weight)?;
        let asn = dim("asn");
        if asn.is_empty() {
            self.add(k, "unmapped", weight)?;
        } else {
            let z = format!("as:{scope}");
            if self.get(&z, asn)?.is_some() || self.rows(&z)?.len() < 512 {
                self.add(&z, asn, weight)?;
            }
        }
        for name in ["access", "exit"] {
            self.add(k, &format!("{name}:{}", dim(name)), weight)?;
        }
        let country = dim("country");
        let location = dim("locality");
        let mut parts = location.split('|');
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(prov), Some(city), None, None) if !prov.is_empty() => {
                self.add(k, &format!("province:{prov}"), weight)?;
                if !city.is_empty() {
                    self.add(k, &format!("town:{location}"), weight)?;
                }
            }
            (Some(cc), Some(area), Some(place), None) if cc == country && !area.is_empty() => {
                let mut add = |name: String| -> Db<()> {
                    if (self.get(k, &name)?.is_some() || self.num(k, "areaFields")? < 1024)
                        && self.add(k, &name, weight)? == weight
                    {
                        self.inc(k, "areaFields")?;
                    }
                    Ok(())
                };
                add(format!("area:{cc}|{area}"))?;
                if !place.is_empty() {
                    add(format!("place:{location}"))?;
                }
            }
            _ => {}
        }
        let cat = dim("traffic");
        let automatic = i64::from(matches!(cat, "bot" | "proxy" | "prefetch"));
        let day = dim("day");
        let hour = dim("hour");
        self.add(k, &format!("class:{cat}"), weight)?;
        self.add(k, &format!("heat:{}:{hour}", dim("weekday")), weight)?;

        let month = day.get(..7).ok_or("missing date")?;
        self.bucket(
            k,
            &format!("h{}", hour.parse::<u32>()? % 24),
            &format!("{day}T{hour}"),
            automatic,
            weight,
        )?;
        self.bucket(
            k,
            &format!("d{}", self.sec / 86400 % 30),
            day,
            automatic,
            weight,
        )?;
        self.bucket(
            k,
            &format!("m{}", month[5..].parse::<u32>()? % 12),
            month,
            automatic,
            weight,
        )?;
        if country != "ZZ" && country.len() == 2 && country.bytes().all(|c| c.is_ascii_uppercase())
        {
            self.add(k, &format!("geo:{country}"), weight)?;
            self.put(k, &format!("seen:{country}"), self.sec);
        }
        Ok(())
    }
    fn remember(&mut self, key: &str, minute: i64, count: usize) -> Db<()> {
        if count == 0 {
            return Ok(());
        }
        let slot = (minute % 1441).to_string();
        let (old, n) = self.pair(key, &slot)?;
        if old != minute || n < count as i64 {
            self.put(key, &slot, format!("{minute}:{count}"));
            self.expire(key, 86520, self.deadline(key)?);
        }
        Ok(())
    }
    fn pair(&self, k: &str, f: &str) -> Db<(i64, i64)> {
        let Some(value) = self.get(k, f)? else {
            return Ok((0, 0));
        };
        let (a, b) = value.split_once(':').ok_or("invalid pair")?;
        Ok((a.parse()?, b.parse()?))
    }
    pub(super) fn online(&mut self, scope: &str, member: &str, read: bool) -> Db<Value> {
        let key = format!("live:{scope}");
        let now = self.ms;
        let minute = now / 60000;
        let since = match self.get("trendStart", "")? {
            Some(s) => s.parse::<i64>()?,
            None => {
                self.put("trendStart", "", now);
                now
            }
        };
        let old = self.check(&key)?;
        let pixel = !read && !member.is_empty() && scope != "@";
        let cached = if pixel {
            self.live.get(scope).copied()
        } else {
            None
        };
        let (mut n, mut next) = if let Some((n, next)) = cached {
            // First scan already pruned expired entries. Exclude this visitor
            // before refreshing them, just like the full scan below.
            match self.get(&key, member)? {
                Some(t) => {
                    let when = t.parse::<i64>()?;
                    if when == now {
                        return Ok(Value::Null);
                    }
                    (n - 1, next - usize::from(when > minute * 60000))
                }
                None => (n, next),
            }
        } else {
            let (mut n, mut next) = (0, 0);
            for (who, t) in self.rows(&key)? {
                if who == member {
                    continue;
                }
                let when = t.parse::<i64>()?;
                if when <= now - 60000 {
                    self.delete(&key, &who);
                    continue;
                }
                n += 1;
                next += usize::from(when > minute * 60000);
            }
            (n, next)
        };
        if !member.is_empty() {
            self.put(&key, member, now);
            self.expire(&key, 61, old);
            n += 1;
            next += usize::from(now > minute * 60000);
            if pixel {
                self.live.insert(scope.to_owned(), (n, next));
            }
        }
        let (mut peak, mut at) = self.pair("peaks", scope)?;
        if n as i64 > peak {
            peak = n as i64;
            at = now;
            self.put("peaks", scope, format!("{peak}:{now}"));
        }
        let history = format!("minutes:{scope}");
        self.check(&history)?;
        self.remember(&history, minute, n)?;
        if scope != "@" {
            self.remember(&history, minute + 1, next)?;
        }
        if !read {
            return Ok(Value::Null);
        }
        Ok(
            json!({"online":n,"peak":peak,"peakAt":at,"now":now,"since":since,"insights":self.metrics(scope)?,"minutes":self.rows(&history)?.into_values().collect::<Vec<_>>()}),
        )
    }
    pub(super) fn visible(&mut self, member: &str, tab: &str, action: &str) -> Db<Value> {
        let key = format!("tabs:{member}");
        let ttl = self.check(&key)?;
        let mut tabs = BTreeMap::new();
        for (id, t) in self.rows(&key)? {
            let t = t.parse::<i64>()?;
            if t.abs() <= self.ms - 36000 {
                self.delete(&key, &id);
            } else {
                tabs.insert(id, t);
            }
        }
        // Negative timestamps reject out-of-order heartbeats after a leave.
        let leave = action == "leave";
        if (tabs.contains_key(tab) || tabs.len() < 64)
            && (leave || tabs.get(tab).is_none_or(|t| *t > 0))
        {
            let t = if leave { -self.ms } else { self.ms };
            tabs.insert(tab.into(), t);
            self.put(&key, tab, t);
        }
        self.expire(&key, 37, ttl);
        let old = self.check("live:@")?;
        if let Some(t) = tabs.values().max().filter(|t| **t > 0) {
            self.put("live:@", member, t - 24000);
            self.expire("live:@", 61, old);
        } else {
            self.delete("live:@", member);
        }
        if leave {
            Ok(json!(1))
        } else {
            self.online("@", "", true)
        }
    }

    pub(super) fn pixel(&mut self, args: &[String], dims: &Value) -> Db<Value> {
        let [_, stack, kind, log, trace, member, point, guard] = args else {
            return Err("invalid pixel arguments".into());
        };
        let (tag, source) = kind
            .strip_prefix("image:")
            .and_then(|s| s.split_once(":~"))
            .ok_or("invalid image")?;
        let points = format!("points:{tag}");
        let mut status = 200;
        if self.total(tag)? == 0
            && self.get("reports", tag)?.is_none()
            && self.limited(&format!("auto:{guard}"), 300)? > 40
        {
            status = 429;
        } else if !point.is_empty() {
            match self.get(&points, point)?.as_deref() {
                Some("0") => status = 410,
                None if self.private(tag)? => status = 404,
                None if self.rows(&points)?.len() >= 64 => status = 429,
                None => self.put(&points, point, 1),
                _ => {}
            }
        }
        if status != 200 {
            let mut entry: Value = serde_json::from_str(log)?;
            let mut sample: Value = serde_json::from_str(trace)?;
            entry["status"] = json!(status);
            entry["bytes"] = json!(0);
            sample["status"] = json!(status);
            self.record(stack, "other", &entry.to_string(), &sample.to_string())?;
            return Ok(json!(status));
        }

        self.record(stack, kind, log, trace)?;
        let mut update = |base: &str| -> Db<()> {
            self.bump(base, dims, member)?;

            let refs = format!("refs:{base}");
            let channel = if source != "none"
                && self.get(&refs, source)?.is_none()
                && self.rows(&refs)?.len() >= 128
            {
                "_other"
            } else {
                source
            };
            self.inc(&refs, channel)?;
            if channel != "_other" {
                let scope = format!("{base}:~{channel}");
                self.bump(&scope, dims, member)?;

                self.trace(stack, &format!("image:{scope}"), trace)?;
            }
            Ok(())
        };
        update(tag)?;
        if !point.is_empty() {
            let scope = format!("{tag}:!{point}");
            update(&scope)?;
            self.trace(stack, &format!("image:{scope}"), trace)?;
        }
        Ok(json!(200))
    }
}
