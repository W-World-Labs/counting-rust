use super::*;
use regex::Regex;
use std::sync::LazyLock;
fn cookie(tag: &str) -> String {
    format!("__Host-Counting-{}", &sha(tag)[..24])
}
pub fn grant(h: &Hit, tag: &str) -> String {
    let name = cookie(tag);
    sha(h
        .h("cookie")
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
        .unwrap_or(""))
}
pub fn locked(tag: &str, nonce: &str) -> Response {
    reply(
        401,
        "text/html; charset=utf-8",
        include_str!("unlock.html").replace("__TAG__", tag).replace(
            "</main>",
            &format!(
                "{}</main>",
                portal::UI["locale.html"].replace("__NONCE__", nonce)
            ),
        ),
    )
}
fn redirect(to: String) -> Response {
    let mut r = reply(303, "text/plain", "");
    set(&mut r, "location", &to);
    r
}
async fn limit(app: &App, ip: IpAddr, prefix: &str, max: u64) -> Result<()> {
    let key = format!(
        "{}:{}",
        sha(&format!("{prefix}|{ip}")),
        Utc::now().timestamp() / 300
    );
    if app.store(&["limit", &key]).await?.as_u64().ok_or(503u16)? > max {
        return Err(429);
    }
    Ok(())
}
pub async fn post(app: &Arc<App>, h: &Hit, tag: &str, body: &[u8]) -> Result<Response> {
    if h.h("origin") != app.origin {
        return Err(403);
    }
    if h.h("content-type").split(';').next() != Some("application/x-www-form-urlencoded") {
        return Err(415);
    }
    let f = parse(body);
    let action = get(&f, "action");
    let auth = grant(h, tag);
    let mut r = redirect(format!("/r/{tag}"));
    let mut login = false;
    match action {
        "sample" => {
            let g = get(&f, "group");
            if g.is_empty()
                || g.len() > 180
                || !g
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.|-".contains(&c))
            {
                return Err(400);
            }
            let v = app.store(&["sample", tag, &auth, g]).await?;
            if let Some(code) = v["error"].as_u64() {
                return Err(code as u16);
            }
            return Ok(json_reply(200, v));
        }
        "issue" | "revoke" => {
            let token = if action == "issue" {
                id()
            } else {
                String::new()
            };
            let code = app.store(&[action, tag, &auth, &sha(&token)]).await?;
            if code != 200 {
                return Err(403);
            }
            return Ok(json_reply(200, json!({"token":token})));
        }
        "add" | "pause" | "resume" => {
            let pt = get(&f, "point");
            if !valid(pt, 48) {
                return Err(400);
            }
            let code = app.store(&["manage", tag, pt, &auth, action]).await?;
            if code != 200 {
                return Err(code.as_u64().unwrap_or(503) as u16);
            }
            return Ok(redirect(format!("/r/{tag}?point={pt}")));
        }
        "lock" => {
            app.store(&["lock", tag, &auth]).await?;
            set(
                &mut r,
                "set-cookie",
                &format!(
                    "{}=; Path=/; Max-Age=0; Secure; HttpOnly; SameSite=Lax",
                    cookie(tag)
                ),
            );
        }
        "create" | "unlock" => {
            let pass = get(&f, "password").to_owned();
            if pass.len() > 72 || pass.contains('\0') {
                return Err(400);
            }
            if action == "create" {
                limit(app, h.ip, "create", 10).await?;
                let hash = match get(&f, "visibility") {
                    "public" => String::new(),
                    "private"
                        if pass.chars().count() >= 8
                            && !pass.trim().is_empty()
                            && pass == get(&f, "confirm") =>
                    {
                        let _permit = app.hashes.try_acquire().map_err(|_| 429u16)?;
                        tokio::task::spawn_blocking(move || bcrypt::hash(pass, 12))
                            .await
                            .map_err(|_| 503u16)?
                            .map_err(|_| 503u16)?
                    }
                    _ => return Err(400),
                };
                if app.store(&["create", tag, &hash]).await? != 1 {
                    return Err(409);
                }
                login = !hash.is_empty();
            } else {
                limit(app, h.ip, tag, 10).await?;
                limit(app, h.ip, "unlock-all", 60).await?;
                let hash = app
                    .store(&["digest", tag])
                    .await?
                    .as_str()
                    .ok_or(503u16)?
                    .to_owned();
                if hash.is_empty() {
                    return Err(400);
                }
                let _permit = app.hashes.try_acquire().map_err(|_| 429u16)?;
                if !tokio::task::spawn_blocking(move || bcrypt::verify(pass, &hash))
                    .await
                    .map_err(|_| 503u16)?
                    .map_err(|_| 503u16)?
                {
                    return Ok(locked(tag, &h.nonce));
                }
                login = true;
            }
        }
        _ => return Err(400),
    }
    if login {
        let token = id();
        app.store(&["grant", tag, &sha(&token)]).await?;
        set(
            &mut r,
            "set-cookie",
            &format!(
                "{}={token}; Path=/; Max-Age=1800; Secure; HttpOnly; SameSite=Lax",
                cookie(tag)
            ),
        );
    }
    Ok(r)
}

static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)bearer|basic\s|authorization|cookie|session|passw|passwd|pwd|secret|token|api[ _-]?key|access[ _-]?key|private[ _-]?key|credential|signature|client[ _-]?id|密钥|密码|口令|令牌|验证码|身份证|手机号|用户[名姓]|邮箱|电话|住址|地址|姓名|-----BEGIN|\bsk[-_]|gh[pousr]_|github_pat_|AKIA|ASIA[A-Z0-9]|xox[baprs]-|eyJ[A-Za-z0-9_-]{4}|[A-Za-z0-9_-]{24}|[0-9]{6}|=").unwrap()
});
static FRAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\s/\\(@])([a-z0-9_$.-]{1,72}\.(?:[cm]?[jt]sx?|vue|svelte|php|py|rs|go|java|kt|rb|cs|cpp|c|html|wasm|dart|swift))(?:[?#][^\s()]*?)?(:[0-9]{1,7}(?::[0-9]{1,7})?)\)?\s*$").unwrap()
});
static FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:at (?:async |new )?)?([A-Za-z_$][A-Za-z0-9_$.]{0,47})(?:\s+\(|\s*@)")
        .unwrap()
});
static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*File "(?:[^"]*[/\\])?([A-Za-z0-9_.-]{1,72}\.py)", line ([0-9]{1,7})(?:, in ([A-Za-z_$][A-Za-z0-9_$.]{0,47}))?\s*$"#).unwrap()
});
fn frame(line: &str) -> Option<String> {
    let (name, file, position) = if let Some(py) = PYTHON.captures(line) {
        (py.get(3), py.get(1)?, format!(":{}", &py[2]))
    } else {
        let f = FRAME.captures(line)?;
        (
            FUNCTION.captures(line).and_then(|m| m.get(1)),
            f.get(1)?,
            f[2].to_owned(),
        )
    };
    let name = name.map(|s| s.as_str()).unwrap_or("");
    if SECRET.is_match(file.as_str()) || SECRET.is_match(name) {
        return None;
    }
    let prefix = if name.is_empty() {
        String::new()
    } else {
        format!("{name} @ ")
    };
    Some(format!("{}{}{}", prefix, file.as_str(), position))
}
static GROUP_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)sk[-_](live|test|proj)[-_]|gh[pousr]_[a-z0-9]{10}|github_pat_|AKIA[A-Z0-9]{12}|xox[baprs]-|eyJ[A-Za-z0-9_-]{8}|[a-f0-9]{24}|[0-9]{11}").unwrap()
});
static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\S*(?:@|://|[/\\?#%]|(?:\d{1,3}\.){3}\d|[a-f0-9]*:[a-f0-9]*:|[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+)\S*|(?:\+?[0-9][() .-]*){6,}").unwrap()
});
fn clean(msg: &str, stack: &str) -> String {
    let first = msg
        .split(['\n', '\r', '\u{2028}', '\u{2029}', '"', '\'', '<', '{', '['])
        .next()
        .unwrap_or_default();
    let first=first.chars().filter(|c|!c.is_control()&&!matches!(*c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).collect::<String>();
    let first = if let Some(m) = SECRET.find(&first) {
        let prefix = &first[..m.start()];
        &prefix[..prefix.rfind(char::is_whitespace).unwrap_or(0)]
    } else {
        &first
    };
    let message = PERSONAL
        .replace_all(first, "[redacted]")
        .chars()
        .take(300)
        .collect::<String>();
    let frames = stack
        .lines()
        .filter_map(frame)
        .take(10)
        .collect::<Vec<_>>()
        .join("\n");
    if message.is_empty() && frames.is_empty() {
        String::new()
    } else {
        json!({"message":message,"stack":frames}).to_string()
    }
}
pub async fn event(app: &App, h: &Hit, body: &[u8]) -> Result<Response> {
    if h.method == Method::OPTIONS {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if h.method != Method::POST {
        return Err(405);
    }
    if h.h("content-type").split(';').next() != Some("application/json") {
        return Err(415);
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| 400u16)?;
    for (key, value) in v.as_object().ok_or(400u16)? {
        let n = match key.as_str() {
            "message" | "stack" if value.is_string() => continue,
            "line" if value.as_u64().is_some_and(|n| n <= 9999999) => continue,
            "project" | "token" => 64,
            "type" => 40,
            "code" | "component" => 48,
            "release" => 32,
            _ => return Err(400),
        };
        let s = value.as_str().ok_or(400u16)?;
        if s.is_empty()
            || s.len() > n
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err(400);
        }
    }
    let tag = v["project"].as_str().ok_or(400u16)?;
    let key = v["token"].as_str().ok_or(400u16)?;
    if !valid(tag, 64)
        || key.len() != 64
        || !key.bytes().all(|b| b.is_ascii_hexdigit())
        || v["type"].is_null()
    {
        return Err(400);
    }
    let group = format!(
        "{}|{}",
        ["type", "code", "component", "release"]
            .map(|k| v[k].as_str().unwrap_or("-"))
            .join("|"),
        v["line"].as_u64().unwrap_or(0)
    );
    if GROUP_SECRET.is_match(&group) {
        return Err(400);
    }
    let sample = clean(
        v["message"].as_str().unwrap_or(""),
        v["stack"].as_str().unwrap_or(""),
    );
    let status = app
        .store(&[
            "event",
            tag,
            &sha(key),
            &group,
            &sha(&h.ip.to_string()),
            &sample,
        ])
        .await?;
    if status != 202 {
        return Err(status.as_u64().unwrap_or(503) as u16);
    }
    Ok(json_reply(202, json!({"accepted":true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_private_data() {
        let v = clean(
            "Screen failed test@example.org token=never-store",
            "at render (https://example.org/never-store/card.js:12:5)\nFile \"/private/app.py\", line 5, in load\nat token (file.js:2)",
        );
        assert!(
            v.contains("Screen failed")
                && v.contains("render @ card.js:12:5")
                && v.contains("load @ app.py:5")
        );
        for secret in ["never-store", "example.org", "token", "private", "file.js"] {
            assert!(!v.contains(secret));
        }
    }
}
