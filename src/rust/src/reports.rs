use super::*;

impl Batch<'_> {
    fn ranked(&self, k: &str) -> Db<Vec<(i64, String)>> {
        let mut out = Vec::new();
        for (name, s) in self.rows(k)? {
            out.push((s.parse()?, name));
        }
        out.sort_unstable_by(|a, b| b.cmp(a));
        Ok(out)
    }
    fn unique(&self, key: &str) -> Db<i64> {
        let rows = self.rows(key)?;
        let empty = 1024.0 - rows.len() as f64;
        let mut sum = empty;
        for value in rows.values() {
            sum += 2f64.powi(-value.parse::<i32>()?);
        }
        let mut estimate = 0.7213 / (1. + 1.079 / 1024.) * 1024. * 1024. / sum;
        if empty > 0. && estimate <= 2560. {
            estimate = 1024. * (1024. / empty).ln();
        }
        Ok(estimate.round() as i64)
    }
    pub(super) fn metrics(&mut self, scope: &str) -> Db<Value> {
        let key = format!("v2:{scope}");
        let mut m = json!({"area":{},"place":{},"province":{},"town":{},"access":{},"exit":{},"heat":{},"traffic":{},"history":{},"countries":{},"recent":{},"uv":self.unique(&format!("uv:{scope}"))?,"pv":0,"networkPV":0,"unmapped":0,"total":self.total(scope)?,"now":self.sec});
        let mut latest = String::new();
        let rows = self.rows(&key)?;
        for (field, value) in &rows {
            if let Some((prefix, name)) = field.split_once(':') {
                let n = value.parse::<i64>()?;
                match prefix {
                    "province" | "town" | "area" | "place" if n >= 3 => m[prefix][name] = json!(n),
                    "access" | "exit" | "heat" => m[prefix][name] = json!(n),
                    "class" => m["traffic"][name] = json!(n),
                    "geo" if n >= 3 => {
                        m["countries"][name] = json!(n);
                        if let Some(t) = rows.get(&format!("seen:{name}"))
                            && t.parse::<i64>()? > self.sec - 60
                        {
                            m["recent"][name] = json!(1);
                        }
                    }
                    _ => {}
                }
            } else if matches!(field.as_str(), "start" | "pv" | "networkPV" | "unmapped") {
                m[field] = json!(value.parse::<i64>()?);
            } else if field.starts_with(['h', 'd', 'm']) && field[1..].parse::<usize>().is_ok() {
                let mut parts = value.split('|');
                let date = parts.next().ok_or("date")?;
                let pv = parts.next().ok_or("pv")?.parse::<i64>()?;
                let auto = parts.next().ok_or("auto")?.parse::<i64>()?;
                m["history"][date] = json!([pv, auto]);
                if date.len() == 10 && date > latest.as_str() {
                    latest = date.into();
                }
            }
        }
        let today = format!("today:{scope}:{latest}");
        self.check(&today)?;
        m["dayUV"] = json!(self.unique(&today)?);
        m["latest"] = json!(latest);
        m["networks"] = json!(
            self.ranked(&format!("as:{scope}"))?
                .into_iter()
                .filter(|(n, _)| *n >= 3)
                .take(50)
                .flat_map(|(n, name)| [name, n.to_string()])
                .collect::<Vec<_>>()
        );
        Ok(m)
    }

    pub(super) fn manage(&mut self, k: &str, point: &str, token: &str, action: &str) -> Db<Value> {
        let private = self.private(k)?;
        if private && !self.granted(k, token)? {
            return Ok(json!(401));
        }
        if !private && self.get("reports", k)?.is_none() && self.total(k)? == 0 {
            return Ok(json!(404));
        }
        if !valid(point, 48) {
            return Ok(json!(400));
        }
        let points = format!("points:{k}");
        let registered = self.get(&points, point)?.is_some();
        let code = match action {
            "add" if registered => 409,
            "add" if self.rows(&points)?.len() >= 64 => 429,
            "add" => {
                self.put(&points, point, 1);
                200
            }
            _ if !private => 403,
            _ if !registered => 404,
            "pause" | "resume" => {
                self.put(&points, point, i64::from(action == "resume"));
                200
            }
            _ => 400,
        };
        Ok(json!(code))
    }
    pub(super) fn card(&self, tag: &str, point: &str) -> Db<Value> {
        if self.private(tag)?
            || (self.get("reports", tag)?.is_none() && self.total(tag)? == 0)
            || (!point.is_empty() && self.get(&format!("points:{tag}"), point)?.is_none())
        {
            return Ok(Value::Null);
        }
        let scope = if point.is_empty() {
            tag.to_owned()
        } else {
            format!("{tag}:!{point}")
        };
        Ok(json!([
            self.total(&scope)?,
            self.unique(&format!("uv:{scope}"))?
        ]))
    }
    pub(super) fn report(
        &mut self,
        k: &str,
        source: &str,
        token: &str,
        point: &str,
        live: bool,
    ) -> Db<Value> {
        let private = self.private(k)?;
        if private && !self.granted(k, token)? {
            return Ok(json!({"error":401}));
        }
        let points = format!("points:{k}");
        if !point.is_empty() && self.get(&points, point)?.is_none() {
            return Ok(json!({"error":404}));
        }
        let base = if point.is_empty() {
            k.to_string()
        } else {
            format!("{k}:!{point}")
        };
        let scope = if source.is_empty() {
            base.clone()
        } else {
            format!("{base}:~{source}")
        };
        let n = self.total(&scope)?;
        if !matches!(source, "" | "none") && n < 3 {
            return Ok(json!({"error":404}));
        }
        if live {
            return self.online(&scope, "", true);
        }
        let mut list = Vec::new();
        for (name, enabled) in self.rows(&points)? {
            let scope = format!("{k}:!{name}");
            list.push(json!([
                name,
                self.total(&scope)?,
                enabled.parse::<i64>()?,
                self.unique(&format!("uv:{scope}"))?
            ]));
        }
        let none = self.total(&format!("{base}:~none"))?;
        let mut refs = Vec::new();
        if none > 0 {
            refs.push(json!(["none", none]))
        }
        let mut low = 0;
        let mut overflow = 0;
        for (count, name) in self.ranked(&format!("refs:{base}"))? {
            if name == "none" {
                continue;
            }
            if count < 3 {
                low += count;
            }
            if name == "_other" {
                overflow = count;
            } else if count >= 3 && refs.len() < 100 + usize::from(none > 0) {
                refs.push(json!([name, count]));
            }
        }
        let mut output = json!({"count":n,"allCount":self.total(&base)?,"projectCount":self.total(k)?,"points":list,"point":point,"overflow":overflow,"low":low,"refs":refs,"untagged":self.num("history",&base)?,"rows":self.flat(&format!("groups:{scope}"))?,"protected":private});
        if private {
            let z = format!("errors:{k}");
            let times = format!("{z}:time");
            self.check(&z)?;
            self.check(&times)?;
            let mut groups = Vec::new();
            for (count, name) in self.ranked(&z)?.into_iter().take(100) {
                groups.push(json!([name, count, self.num(&times, &name)?]));
            }
            output["telemetry"] =
                json!({"enabled":i64::from(self.get("telemetry",k)?.is_some()),"groups":groups});
        }
        Ok(output)
    }
    pub(super) fn sample(&mut self, k: &str, group: &str) -> Db<Value> {
        let z = format!("errors:{k}");
        let key = format!("{z}:sample:{group}");
        self.check(&z)?;
        if self.get(&z, group)?.is_some()
            && self.check(&key)?.is_some()
            && let Some(v) = self.get(&key, "")?
        {
            return Ok(serde_json::from_str(&v)?);
        }
        Ok(json!({"error":404}))
    }
    pub(super) fn event(
        &mut self,
        k: &str,
        token: &str,
        group: &str,
        peer: &str,
        sample: &str,
    ) -> Db<Value> {
        if self.get("telemetry", k)?.as_deref() != Some(token) {
            return Ok(json!(403));
        }
        let z = format!("errors:{k}");
        let times = format!("{z}:time");
        let ttl = self.check(&z)?;
        let old = self.check(&times)?;
        if self.limited(&format!("{z}:peer:{peer}"), 60)? > 30
            || self.limited(&format!("{z}:limit"), 60)? > 300
            || (self.get(&z, group)?.is_none() && self.rows(&z)?.len() >= 100)
        {
            return Ok(json!(429));
        }
        if !sample.is_empty() {
            let mut data: Value = serde_json::from_str(sample)?;
            data["at"] = json!(self.sec);
            let key = format!("{z}:sample:{group}");
            let expiry = self.check(&key)?;
            self.put(&key, "", data);
            self.expire(&key, 604800, expiry);
        }
        self.inc(&z, group)?;
        self.put(&times, group, self.sec);
        self.expire(&z, 2592000, ttl);
        self.expire(&times, 2592000, old);
        Ok(json!(202))
    }
}
