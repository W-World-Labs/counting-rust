use super::*;
use std::{os::unix::fs::FileExt, sync::LazyLock};

pub static UI: LazyLock<Fields> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../shared/ui.json")).expect("invalid frontend build")
});

fn signed(app: &App, text: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(app.key.as_bytes()).unwrap();
    mac.update(text.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}
fn hex_id(v: &str) -> bool {
    v.len() == 32
        && v.bytes()
            .all(|x| x.is_ascii_digit() || matches!(x, b'a'..=b'f'))
}
fn session<'a>(app: &App, h: &'a Hit) -> Option<&'a str> {
    let cookie = h
        .h("cookie")
        .split(';')
        .find_map(|s| s.trim().strip_prefix("__Host-Counting-Live="))?;
    let (id, sig) = cookie.split_once('.')?;
    if !hex_id(id) || sig.len() != 64 {
        return None;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(app.key.as_bytes()).ok()?;
    mac.update(format!("live:{id}").as_bytes());
    mac.verify_slice(&hex::decode(sig).ok()?).ok()?;
    Some(id)
}
pub async fn presence(app: &App, h: &Hit) -> Result<Response> {
    if h.method != Method::POST {
        return Err(405);
    }
    if h.h("origin") != app.origin {
        return Err(403);
    }
    let tab = h.h("x-counting-tab");
    let action = h.h("x-counting-presence");
    if !hex_id(tab) || !matches!(action, "pulse" | "leave") {
        return Err(400);
    }
    let member = session(app, h)
        .map(|v| signed(app, &format!("member:{v}"))[..32].to_owned())
        .unwrap_or_else(|| h.member(app, "@"));
    let out = app.store(&["visible", &member, tab, action]).await?;
    Ok(if action == "leave" {
        reply(204, "application/json", "")
    } else {
        json_reply(200, out)
    })
}
pub fn encoded(h: &Hit, mime: &str, body: Vec<u8>, ttl: u32) -> Result<Response> {
    let mut r = if body.len() > 512
        && h.h("accept-encoding")
            .split(',')
            .any(|v| v.trim().eq_ignore_ascii_case("gzip"))
    {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&body).map_err(|_| 503u16)?;
        let mut r = reply(200, mime, encoder.finish().map_err(|_| 503u16)?);
        set(&mut r, "content-encoding", "gzip");
        r
    } else {
        reply(200, mime, body)
    };
    if ttl > 0 {
        set(
            &mut r,
            "cache-control",
            if ttl == 86400 {
                "public, max-age=86400"
            } else {
                "public, max-age=31536000, immutable"
            },
        );
        set(&mut r, "cross-origin-resource-policy", "same-origin");
    }
    set(&mut r, "vary", "Accept-Encoding");
    Ok(r)
}
pub fn shell(
    app: &App,
    h: &Hit,
    tag: Option<&str>,
    technical: bool,
    secured: bool,
) -> Result<Response> {
    let q = parse(h.uri.query().unwrap_or("").as_bytes());
    let point = get(&q, "point");
    let title = match tag {
        Some(k) if !point.is_empty() => format!("{k} / {point}"),
        Some(k) => k.into(),
        None if technical => "性能监控".into(),
        None => "访问概览".into(),
    };
    let report = tag.is_some();
    let render = || {
        UI[if technical {
            "performance.html"
        } else {
            "console.html"
        }]
        .replace(
            "__MODE__",
            if secured {
                "report secured"
            } else if report {
                "report"
            } else {
                "overview"
            },
        )
        .replace(
            "__RUNTIME__",
            if technical {
                if app.database() == "redb" {
                    "C / Rust × redb"
                } else {
                    "C / Rust × Redis"
                }
            } else if secured {
                "密码保护 · 已解锁"
            } else if report {
                "公开报告"
            } else {
                "实时统计"
            },
        )
        .replace("__CHANNELS__", if report { "" } else { "hidden" })
        .replace(
            "__NAV__",
            if report {
                "图片报告"
            } else if technical {
                "请求分类"
            } else {
                ""
            },
        )
        .replace(
            "__CAPTION__",
            if technical {
                "请求耗时、服务吞吐与运行状态"
            } else if secured {
                "图片访问与来源统计 · 私密报告"
            } else if report {
                "图片访问与来源统计 · 公开报告"
            } else {
                "首页访问统计 · 每 12 秒更新在线趋势与地区分布"
            },
        )
        .replace("__TITLE__", &title)
    };
    static OVERVIEW: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let html = if !technical && !report {
        OVERVIEW.get_or_init(render).replace("__NONCE__", &h.nonce)
    } else {
        render().replace("__NONCE__", &h.nonce)
    };
    let mut r = encoded(h, "text/html; charset=utf-8", html.into_bytes(), 0)?;
    if !report && !technical && session(app, h).is_none() {
        let key = &id()[..32];
        let sig = signed(app, &format!("live:{key}"));
        set(
            &mut r,
            "set-cookie",
            &format!("__Host-Counting-Live={key}.{sig}; Path=/; Secure; HttpOnly; SameSite=Strict"),
        );
    }
    Ok(r)
}
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0xdb8 | 0..=255, ..] | [0x3fff, 0..=4095, ..]
                )
        }
    }
}
fn octets(ip: IpAddr) -> Vec<u8> {
    match ip {
        IpAddr::V4(v) => v.octets().to_vec(),
        IpAddr::V6(v) => v.octets().to_vec(),
    }
}
fn index(app: &App, name: &str) -> Option<Value> {
    serde_json::from_slice(&fs::read(app.dir.join(name)).ok()?).ok()
}
pub fn city(app: &App, key: &[u8]) -> Option<[String; 4]> {
    let idx = index(app, "city-index.json")?;
    let prefix = idx["prefix"].as_str()?;
    let hash = prefix.strip_prefix("city-")?;
    if hash.len() != 12 || !hash.bytes().all(|v| v.is_ascii_hexdigit()) {
        return None;
    }
    let n = key.len();
    let width = n + 4;
    let v = if n == 4 { "4" } else { "6" };
    for (i, part) in idx[v].as_array()?.iter().enumerate() {
        if hex::decode(part[0].as_str()?).ok()?.as_slice() < key {
            continue;
        }
        let f = fs::File::open(app.dir.join(format!("{prefix}-{v}-{i}.bin"))).ok()?;
        let size = f.metadata().ok()?.len();
        if size != part[1].as_u64()? || size == 0 || size % width as u64 != 0 {
            return None;
        }
        let (mut lo, mut hi) = (0, size / width as u64 - 1);
        let mut buf = [0; 16];
        while lo < hi {
            let m = (lo + hi) / 2;
            f.read_exact_at(&mut buf[..n], m * width as u64).ok()?;
            if &buf[..n] < key { lo = m + 1 } else { hi = m }
        }
        let mut off = [0; 4];
        f.read_exact_at(&mut off, lo * width as u64 + n as u64)
            .ok()?;
        let off = u32::from_be_bytes(off) as u64;
        let dict = fs::File::open(app.dir.join(format!("{prefix}-labels.bin"))).ok()?;
        let mut len = [0; 2];
        dict.read_exact_at(&mut len, off).ok()?;
        let mut data = vec![0; u16::from_be_bytes(len) as usize];
        dict.read_exact_at(&mut data, off + 2).ok()?;
        return serde_json::from_slice(&data).ok();
    }
    None
}
pub async fn lookup(app: &App, h: &mut Hit) -> Result<Response> {
    let now = Utc::now().timestamp();
    let limit = format!("ip:{}", now / 60);
    let peer = signed(app, &h.ip.to_string());
    if app
        .store(&["limit", &limit])
        .await?
        .as_u64()
        .ok_or(503u16)?
        > 1200
        || app
            .store(&["limit", &format!("{limit}:{peer}")])
            .await?
            .as_u64()
            .ok_or(503u16)?
            > 60
    {
        let mut r = json_reply(429, json!({"error":"unavailable"}));
        set(&mut r, "retry-after", &(60 - now % 60).to_string());
        return Ok(r);
    }
    let query = h.uri.query().unwrap_or("");
    let ip = if query.is_empty() {
        Some(h.ip)
    } else if query.starts_with("ip=") && !query.contains(['&', ';']) {
        get(&parse(query.as_bytes()), "ip").parse().ok()
    } else {
        None
    };
    let Some(ip) = ip.filter(|v| public(*v)) else {
        return Ok(json_reply(400, json!({"error":"expected_one_public_ip"})));
    };
    let key = octets(ip);
    let [continent, country, region, city] = city(app, &key).ok_or(503u16)?;
    h.tick("city");
    let (asn, network) = app.geo.network(&key);
    h.tick("link");
    let mut r = json_reply(
        200,
        json!({"ip":ip.to_string(),"continent":continent,"country":country,"region":region,"city":city,"asn":asn,"network":network,"service":"Counting","approximate":true}),
    );
    set(&mut r, "link", "</api/ip/credits>; rel=\"describedby\"");
    Ok(r)
}
pub fn file(app: &App, h: &mut Hit) -> Result<Response> {
    let path = h.path.as_str();
    if let Some(name) = path.strip_prefix("/assets/") {
        h.kind = "asset".into();
        let mime = if name.ends_with(".js") {
            "text/javascript; charset=utf-8"
        } else if name.ends_with(".css") {
            "text/css; charset=utf-8"
        } else {
            return Err(404);
        };
        return encoded(
            h,
            mime,
            UI.get(name).ok_or(404u16)?.as_bytes().to_vec(),
            31536000,
        );
    }
    h.kind = "atlas".into();
    let data = if let Some(cc) = path
        .strip_prefix("/regions/")
        .and_then(|s| s.strip_suffix(".json"))
    {
        if cc.len() != 2 || !cc.bytes().all(|c| c.is_ascii_uppercase()) {
            return Err(404);
        }
        let idx = index(app, "regions-index.json").unwrap_or_default();
        if idx[cc].is_null() {
            return Ok(json_reply(200, json!([])));
        }
        let size = idx[cc][1]
            .as_u64()
            .filter(|s| *s <= 1048576)
            .ok_or(503u16)?;
        let mut data = vec![0; size as usize];
        fs::File::open(app.dir.join("regions.bin"))
            .and_then(|f| f.read_exact_at(&mut data, idx[cc][0].as_u64().unwrap_or(u64::MAX)))
            .map_err(|_| 503u16)?;
        data
    } else {
        let file = match path {
            "/world.json" => "world.json",
            "/atlas24.json" => "atlas.json",
            _ => return Err(404),
        };
        fs::read(app.dir.join(file)).unwrap_or_else(|_| b"{}".to_vec())
    };
    let ttl = if data.len() > 2 { 86400 } else { 0 };
    encoded(h, "application/json", data, ttl)
}
