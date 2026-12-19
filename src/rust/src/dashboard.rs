use super::*;
use std::collections::HashSet;

fn stats(rows: &Value) -> Value {
    let mut out = json!({});
    let cut = (Utc::now() - chrono::Duration::days(6))
        .format("%F")
        .to_string();
    for pair in rows
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
    {
        let Some((k, label)) = pair[0].as_str().and_then(|s| s.split_once('|')) else {
            continue;
        };
        let n = pair[1]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or_default();
        if k == "day" && label < cut.as_str() {
            continue;
        }
        let label = if n < 3 && !matches!(k, "hour" | "day" | "weekday") {
            "低频合计"
        } else {
            label
        };
        out[k][label] = json!(out[k][label].as_u64().unwrap_or_default() + n);
    }
    out
}
async fn profile(app: &App, kind: &str) -> Result<Value> {
    let rows = app.store(&["profile", "C", kind]).await?;
    let mut cols: HashMap<String, Vec<f64>> = HashMap::new();
    let mut workers = HashSet::new();
    let (mut errors, mut first, mut last, mut n) = (0, 0, 0, 0);
    let mut trend = vec![];
    let mut batch = json!({});
    let mut hist = [0; 16];
    for raw in rows
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .rev()
    {
        let Ok(r) = serde_json::from_str::<Value>(raw.as_str().unwrap_or("")) else {
            continue;
        };
        let Ok(t) = serde_json::from_str::<Value>(r["t"].as_str().unwrap_or("")) else {
            continue;
        };
        last = r["at"].as_i64().unwrap_or_default();
        if n == 0 {
            first = last;
        }
        n += 1;
        if r["status"].as_u64().unwrap_or_default() >= 400 {
            errors += 1;
        }
        workers.insert(r["worker"].clone());
        let total = t["total"].as_f64().unwrap_or_default();
        hist[(total.log2().floor() + 5.).clamp(0., 15.) as usize] += 1;
        if let Some(values) = t.as_object() {
            for (k, x) in values {
                let Some(v) = x.as_f64() else { continue };
                cols.entry(k.clone()).or_default().push(v);
                batch[k] = json!(batch[k].as_f64().unwrap_or_default() + v / 8.);
            }
        }
        if n % 8 == 0 {
            trend.push(batch);
            batch = json!({});
        }
    }
    if n == 0 {
        return Ok(Value::Null);
    }
    let mut phases = json!({});
    for (k, mut values) in cols {
        let m = values.len();
        if m < 3 {
            continue;
        }
        values.sort_unstable_by(f64::total_cmp);
        let q = |p: usize| values[(m * p).div_ceil(100) - 1];
        phases[k] = json!([
            values.iter().sum::<f64>() / m as f64,
            q(50),
            q(95),
            q(99),
            q(100),
            m
        ]);
    }
    Ok(
        json!({"n":n,"errors":errors,"workers":workers.len(),"span":(last-first) as f64/1000.,"phases":phases,"hist":hist,"trend":trend}),
    )
}

pub async fn render(app: &App, h: &mut Hit, tag: Option<&str>, api: bool) -> Result<Response> {
    let q = parse(h.uri.query().unwrap_or("").as_bytes());
    let live = !api && h.h("x-counting-presence") == "1" && h.method == Method::GET;
    let technical = matches!(h.path.as_str(), "/performance" | "/api/data/performance")
        || tag.is_some() && get(&q, "performance") == "1";
    let mut data;
    if let Some(tag) = tag {
        let (pt, source) = (get(&q, "point"), get(&q, "source"));
        if (!pt.is_empty() && !valid(pt, 48))
            || (!matches!(source, "" | "none") && !analytics::domain(source))
        {
            return Err(400);
        }
        if live {
            h.kind = "presence".into();
        }
        data = app
            .store(&[
                if live { "live" } else { "report" },
                tag,
                source,
                &access::grant(h, tag),
                pt,
            ])
            .await?;
        if !api && data["error"] == 401 {
            return Ok(access::locked(tag, &h.nonce));
        }
        if let Some(code) = data["error"].as_u64() {
            return Err(code as u16);
        }
        if live {
            return Ok(json_reply(200, data));
        }
        if !api {
            return portal::shell(app, h, Some(tag), technical, data["protected"] == true);
        }
        h.tick("report");
        data["ref"] = json!(source);
        for k in ["refs", "points"] {
            if !data[k].is_array() {
                data[k] = json!([])
            }
        }
        if technical {
            let mut name = format!("image:{tag}");
            if !pt.is_empty() {
                name.push_str(&format!(":!{pt}"))
            }
            if !source.is_empty() {
                name.push_str(&format!(":~{source}"))
            }
            data["profiles"] = json!({"page":profile(app,&name).await?});
        }
    } else if live {
        h.kind = "presence".into();
        return Ok(json_reply(200, app.store(&["pulse", ""]).await?));
    } else if technical {
        if !api {
            h.kind = "performance".into();
            return portal::shell(app, h, None, true, false);
        }
        data = json!({"count":app.store(&["read"]).await?,"rates":app.store(&["rates"]).await?,"profiles":{}});
        data["bench"] = app.bench.clone();
        for key in [
            "page",
            "read",
            "report",
            "presence",
            "performance",
            "other",
            "image",
            "atlas",
            "telemetry",
        ] {
            data["profiles"][key] = profile(app, key).await?;
        }
    } else if api {
        data = app.store(&["snapshot"]).await?;
        h.tick("redis");
    } else if q.contains_key("read") || h.method == Method::HEAD {
        h.kind = "read".into();
        let count = app.store(&["read"]).await?;
        h.tick("redis");
        return Ok(json_reply(
            200,
            json!({"count":count,"database":app.database(),"runtime":"Rust"}),
        ));
    } else {
        h.kind = "page".into();
        let dims = analytics::dimensions(app, h);
        app.store(&[
            "hit",
            "@",
            &h.referer,
            &dims.to_string(),
            &h.member(app, "@"),
            "shell",
        ])
        .await?;
        h.tick("redis");
        return portal::shell(app, h, None, false, false);
    }
    data["stats"] = stats(&data["rows"]);
    data.as_object_mut().ok_or(503u16)?.remove("rows");
    data["database"] = json!(app.database());
    data["stack"] = json!("C");
    data["technical"] = json!(technical);
    data["tag"] = json!(tag);
    data["cityMeta"] = app.geo.city.clone();
    data["feed"] = app.geo.feed.clone();
    if data["profiles"].is_null() {
        data["profiles"] = json!({})
    }
    h.tick("profile");
    portal::encoded(h, "application/json", data.to_string().into_bytes(), 0)
}
