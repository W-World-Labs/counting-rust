use super::*;
use std::sync::{LazyLock, Mutex};

// Only these two validated path components ever enter the fixed GitHub URL or SVG.
fn repository(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    valid(owner, 39)
        && !owner.contains('_')
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !matches!(name, "" | "." | "..")
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

async fn fetch(repo: &str, token: Option<&str>) -> Option<u64> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .user_agent("Counting-README-card")
        .build()
        .ok()?;
    let mut request = client.get(format!("https://api.github.com/repos/{repo}"));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 131072 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    public_stars(&data)
}

fn public_stars(data: &Value) -> Option<u64> {
    if data["private"] != false || data["visibility"] != "public" {
        return None;
    }
    data["stargazers_count"].as_u64()
}

#[derive(Default)]
struct Cache {
    entries: HashMap<String, (Instant, Option<u64>)>,
    requests: Vec<Instant>,
}
impl Cache {
    // A missing outer value reserves a fetch. A missing inner value means unavailable.
    fn lookup(&mut self, key: &str, now: Instant) -> Option<Option<u64>> {
        self.entries.retain(|_, (expiry, _)| *expiry > now);
        if let Some((_, stars)) = self.entries.get(key) {
            return Some(*stars);
        }
        self.requests
            .retain(|t| now.duration_since(*t) < Duration::from_secs(3600));
        if self.requests.len() >= 48 {
            return Some(None);
        }
        self.requests.push(now);
        self.entries
            .insert(key.into(), (now + Duration::from_secs(300), None));
        None
    }
}

async fn stars(app: &App, repo: &str) -> Option<u64> {
    static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
    let key = repo.to_ascii_lowercase();
    let redis = matches!(app.storage, Storage::Redis(..));
    if redis {
        let v = app.store(&["stars", &key]).await.ok()?;
        if v != true {
            return v.as_u64();
        }
    } else if let Some(old) = CACHE.lock().ok()?.lookup(&key, Instant::now()) {
        return old;
    }
    let n = fetch(&key, app.github_token.as_deref()).await?;
    if redis {
        let _ = app.store(&["stars-set", &key, &n.to_string()]).await;
    } else {
        CACHE
            .lock()
            .ok()?
            .entries
            .insert(key, (Instant::now() + Duration::from_secs(3600), Some(n)));
    }
    Some(n)
}

pub async fn render(app: &App, h: &mut Hit, tag: &str) -> Result<Response> {
    let q = parse(h.uri.query().unwrap_or("").as_bytes());
    let repo = get(&q, "repo");
    let point = get(&q, "point");
    let lang = get(&q, "lang");
    if !valid(tag, 64)
        || !repository(repo)
        || (!point.is_empty() && !valid(point, 48))
        || !matches!(lang, "" | "en" | "zh-CN")
        || q.keys()
            .any(|k| !matches!(k.as_str(), "repo" | "point" | "lang"))
    {
        return Err(400);
    }
    // Never accept a session grant, even when previewed by a signed-in owner.
    let stats = app.store(&["card", tag, point]).await?;
    let pv = stats[0].as_u64().ok_or(404u16)?;
    let uv = stats[1].as_u64().ok_or(404u16)?;
    h.tick("report");
    let count = stars(app, repo).await;
    h.tick("github");
    let labels = if lang == "zh-CN" {
        ["GitHub Stars", "估算访客", "浏览量"]
    } else {
        ["GitHub Stars", "Est. visitors", "Page views"]
    };
    let mut rows = String::new();
    for (i, n) in [count, Some(uv), Some(pv)].into_iter().enumerate() {
        let x = 24 + i * 195;
        let value = n.map_or_else(|| "—".into(), |v| v.to_string());
        let size = 34.min(246 / value.len());
        let label = labels[i];
        rows.push_str(&format!(r##"<text x="{x}" y="88" font-size="15" fill="#bfc1cb">{label}</text><text x="{x}" y="128" font-weight="700" font-size="{size}">{value}</text>"##));
    }
    let title = if repo.len() > 43 {
        format!("{}…", &repo[..42])
    } else {
        repo.into()
    };
    let scope = if point.is_empty() {
        tag.to_owned()
    } else {
        format!("{tag} / {point}")
    };
    let width = if scope.len() > 54 {
        r#" textLength="430" lengthAdjust="spacingAndGlyphs""#
    } else {
        ""
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="610" height="184" viewBox="0 0 610 184" role="img">
<title>{repo} · {scope} · Counting</title><rect width="610" height="184" rx="14" fill="#111217"/>
<g font-family="system-ui,sans-serif" fill="#fff"><path fill="#ff6357" d="M24 25h5v15h-5zM32 17h5v23h-5zM40 23h5v17h-5zM48 30h5v10h-5z"/>
<text x="66" y="39" font-size="19" font-weight="600">{title}</text><path stroke="#343640" d="M24 57H586"/>{rows}
<text x="24" y="164" font-size="13" fill="#bfc1cb"{width}>{scope}</text>
<text x="586" y="164" text-anchor="end" font-size="14" fill="#ff857e">Counting ↗</text></g></svg>"##
    );
    let mut r = reply(200, "image/svg+xml; charset=utf-8", svg);
    if count.is_some() {
        set(&mut r, "cache-control", "public, max-age=300");
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        let mut data = json!({"private":false, "visibility":"public", "stargazers_count": 0});
        assert_eq!(public_stars(&data), Some(0));
        data["private"] = json!(true);
        assert_eq!(public_stars(&data), None);
        assert!(repository("W-World-Labs/counting-rust"));
        for bad in ["a/..", "a/b/c", "a/b?", "evil@host/b", "a/<svg>", "a/%20"] {
            assert!(!repository(bad))
        }
        let mut cache = Cache::default();
        let now = Instant::now();
        for i in 0..48 {
            assert_eq!(cache.lookup(&i.to_string(), now), None)
        }
        assert_eq!(cache.lookup("0", now), Some(None));
        assert_eq!(cache.lookup("next", now), Some(None));
        assert_eq!(cache.lookup("next", now + Duration::from_secs(3601)), None);
    }
}
