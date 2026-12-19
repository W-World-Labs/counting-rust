mod access;
mod analytics;
mod card;
mod cgi;
mod dashboard;
#[cfg(any(target_os = "linux", test))]
mod numa;
mod portal;
mod standalone;
mod tune;

#[cfg(all(target_os = "linux", target_env = "musl"))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

use axum::{
    Router,
    body::{Bytes, to_bytes},
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use hmac::{Hmac, Mac};
use redis::{Script, aio::ConnectionManager};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    io::Write,
    net::{IpAddr, SocketAddr},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use url::Url;

type Result<T> = std::result::Result<T, u16>;
type Fields = HashMap<String, String>;
fn parse(raw: &[u8]) -> Fields {
    url::form_urlencoded::parse(raw).into_owned().collect()
}
fn get<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields.get(key).map(String::as_str).unwrap_or("")
}
fn header<'a>(headers: &'a HeaderMap, key: &str) -> &'a str {
    headers.get(key).and_then(|v| v.to_str().ok()).unwrap_or("")
}
fn id() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}
fn sha(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}
fn valid(s: &str, n: usize) -> bool {
    !s.is_empty()
        && s.len() <= n
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
enum Storage {
    Redis(ConnectionManager, Script),
    Local(standalone::Store),
}
struct App {
    cgi_start: Option<Instant>,
    storage: Storage,
    tuner: Option<Arc<tune::Tuner>>,
    host: String,
    origin: String,
    key: String,
    worker: String,
    trust_proxy: bool,
    github_token: Option<String>,
    hashes: tokio::sync::Semaphore,
    geo: analytics::Geo,
    dir: PathBuf,
    bench: Value,
}
impl App {
    fn database(&self) -> &'static str {
        match self.storage {
            Storage::Local(_) => "redb",
            Storage::Redis(..) => "Redis",
        }
    }
    async fn store(&self, args: &[&str]) -> Result<Value> {
        let (mut db, script) = match &self.storage {
            Storage::Local(store) => return store.store(args).await,
            Storage::Redis(db, script) => (db.clone(), script),
        };
        let mut invoke = script.prepare_invoke();
        for arg in args {
            invoke.arg(*arg);
        }
        let s: String = tokio::time::timeout(Duration::from_secs(4), invoke.invoke_async(&mut db))
            .await
            .map_err(|_| 503u16)?
            .map_err(|_| 503u16)?;
        serde_json::from_str(&s).map_err(|_| 503)
    }
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut workers = 2;
    if env::var_os("GATEWAY_INTERFACE").is_none()
        && env::args_os().nth(1).is_some_and(|v| v == "standalone")
    {
        #[cfg(target_os = "linux")]
        numa::configure()?;
        let available = std::thread::available_parallelism()?.get();
        workers = match env::var("COUNTING_HTTP_WORKERS") {
            Err(env::VarError::NotPresent) => {
                available.min(if cfg!(target_os = "linux") { 4 } else { 2 })
            }
            value => value?
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=64).contains(n))
                .ok_or("Expected COUNTING_HTTP_WORKERS between 1 and 64")?
                .min(available),
        };
        eprintln!("Counting HTTP workers={workers}");
    }
    let mut alternate = None;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()?
        .block_on(run(workers, &mut alternate))
}

async fn run(
    workers: usize,
    alternate: &mut Option<tokio::runtime::Runtime>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let is_cgi = env::var_os("GATEWAY_INTERFACE").is_some();
    let cgi_start = is_cgi.then(Instant::now);
    let cfg: Value = match (is_cgi, option_env!("COUNTING_CGI_CONFIG")) {
        (true, Some(file)) => {
            let path = PathBuf::from(file);
            if !path.is_absolute() || path.symlink_metadata()?.permissions().mode() & 0o077 != 0 {
                return Err("Expected a private, absolute CGI configuration path".into());
            }
            serde_json::from_slice(&fs::read(path)?)?
        }
        _ => Value::Null,
    };
    let setting = |name: &str| {
        cfg[name]
            .as_str()
            .map(str::to_owned)
            .or_else(|| env::var(name).ok())
    };
    let command = if is_cgi { None } else { env::args().nth(1) };
    let local = match command.as_deref() {
        Some("standalone") => true,
        None | Some("init") => false,
        Some("--version" | "-V") => {
            println!("counting-rust {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "counting-rust standalone    Start local redb service at http://127.0.0.1:8080 (./counting-data)\ncounting-rust init          Initialize an empty Redis database\ncounting-rust               Serve with configured Redis\nSettings: PORT, COUNTING_DATA, COUNTING_ORIGIN, COUNTING_TRUST_PROXY, COUNTING_REDB_SYNC=everysec|always"
            );
            return Ok(());
        }
        _ => return Err("Unknown command. Try --help".into()),
    };
    let port = if is_cgi {
        8080
    } else {
        setting("PORT")
            .unwrap_or_else(|| "8080".into())
            .parse::<u16>()?
    };
    if port == 0 {
        return Err("Expected a nonzero PORT".into());
    }
    let dir = match setting("COUNTING_DATA") {
        Some(path) => PathBuf::from(path),
        None if local => env::current_dir()?.join("counting-data"),
        None => return Err("Missing COUNTING_DATA".into()),
    };
    if !dir.is_absolute() {
        return Err("Use an absolute data directory".into());
    }
    if local && !dir.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err("Use a private directory (0700)".into());
    }
    let mut tuner = None;
    let (storage, key) = if local {
        let auto = match env::var("COUNTING_AUTOTUNE").as_deref() {
            Ok("off") => false,
            Ok("on") | Err(env::VarError::NotPresent) => {
                env::var_os("COUNTING_HTTP_WORKERS").is_none()
            }
            _ => return Err("Expected COUNTING_AUTOTUNE=on or off".into()),
        };
        let mode = tune::Mode::default();
        let (db, key, lanes) = standalone::Store::open(&dir, mode.clone(), auto)?;
        if auto && lanes >= 2 {
            let n = if lanes >= 7 {
                8
            } else if workers >= 4 {
                2
            } else {
                3.min(std::thread::available_parallelism()?.get())
            };
            let rt = alternate.insert(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(n)
                    .thread_name("count-http-alt")
                    .enable_all()
                    .build()?,
            );
            tuner = Some(tune::Tuner::start(
                mode,
                rt.handle().clone(),
                [workers, n],
                lanes,
            ));
        }
        (Storage::Local(db), key)
    } else {
        if dir.join("counting.redb").try_exists()? {
            return Err("Use standalone for this directory".into());
        }
        let socket = setting("COUNTING_REDIS_SOCKET")
            .map(PathBuf::from)
            .unwrap_or(dir.join("redis.sock"));
        let url = Url::from_file_path(socket).map_err(|_| "Invalid socket path")?;
        let mut db = redis::Client::open(format!("redis+unix:{}", &url.as_str()[5..]))?
            .get_connection_manager()
            .await?;
        let file = dir.join("presence.key");
        if !is_cgi && env::args().nth(1).as_deref() == Some("init") {
            if !file.exists() {
                fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(&file)?
                    .write_all(id().as_bytes())?;
            }
            read_key(&file)?;
            let ok:i32=Script::new("if redis.call('DBSIZE')~=0 then return 0 end redis.call('MSET','count:r1:ready','1','count:r1:active','1') return 1").invoke_async(&mut db).await?;
            if ok != 1 {
                return Err("Nonempty database, no Redis changes made".into());
            }
            println!("Initialized Counting");
            return Ok(());
        }
        let key = read_key(&file)?;
        let ready: u32 = redis::cmd("EXISTS")
            .arg("count:r1:ready")
            .arg("count:r1:active")
            .query_async(&mut db)
            .await?;
        if ready != 2 {
            return Err("Redis is not initialized".into());
        }
        (
            Storage::Redis(
                db,
                Script::new(include_str!("../../shared/requests.lua").trim()),
            ),
            key,
        )
    };
    let loopback = if port == 80 {
        "http://127.0.0.1".to_string()
    } else {
        format!("http://127.0.0.1:{port}")
    };
    let origin = setting("COUNTING_ORIGIN")
        .or_else(|| local.then(|| loopback.clone()))
        .ok_or("Missing COUNTING_ORIGIN")?;
    let u = Url::parse(&origin)?;
    if (u.scheme() != "https" && !(local && origin == loopback))
        || u.origin().ascii_serialization() != origin
    {
        return Err("Expected an HTTPS origin without a trailing slash".into());
    }
    let host = origin.split_once("://").unwrap().1.to_string();
    let page = env::var("REQUEST_URI").unwrap_or_default();
    let state = Arc::new(App {
        cgi_start,
        storage,
        tuner,
        host,
        origin,
        key,
        worker: id()[..16].into(),
        trust_proxy: !is_cgi && env::var("COUNTING_TRUST_PROXY").as_deref() == Ok("1"),
        github_token: setting("COUNTING_GITHUB_TOKEN").filter(|s| !s.is_empty()),
        hashes: tokio::sync::Semaphore::new(4),
        geo: analytics::Geo::load(&dir)?,
        bench: if !is_cgi || page.starts_with("/api/data/performance") {
            fs::read(dir.join("bench-shared.json"))
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default()
        } else {
            Value::Null
        },
        dir,
    });
    if is_cgi {
        return cgi::run(state).await;
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Counting Rust listening on {}", listener.local_addr()?);
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let server = axum::serve(
        listener,
        Router::new()
            .fallback(handle)
            .with_state(state.clone())
            .into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {_=term.recv()=>(),_=interrupt.recv()=>()}
    })
    .await;
    if let Some(t) = &state.tuner {
        t.drain().await;
    }
    if let Storage::Local(store) = &state.storage {
        store
            .store(&[])
            .await
            .map_err(|_| "Standalone checkpoint failed")?;
    }
    server?;
    Ok(())
}
fn read_key(path: &std::path::Path) -> std::io::Result<String> {
    let meta = path.symlink_metadata()?;
    let key = fs::read_to_string(path)?.trim().to_owned();
    if !meta.is_file()
        || meta.permissions().mode() & 0o077 != 0
        || key.len() != 64
        || !key.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(std::io::Error::other("Invalid presence.key or permissions"));
    }
    Ok(key)
}

struct Hit {
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    ip: IpAddr,
    protocol: String,
    referer: String,
    kind: String,
    path: String,
    home: bool,
    pixel: Option<(String, String)>,
    detail: Value,
    last: Instant,
    t: Value,
    nonce: String,
}
impl Hit {
    fn h(&self, k: &str) -> &str {
        header(&self.headers, k)
    }
    fn tick(&mut self, k: &str) {
        let now = Instant::now();
        self.t[k] = json!((now - self.last).as_secs_f64() * 1000.);
        self.last = now;
    }
    fn member(&self, app: &App, scope: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(app.key.as_bytes()).unwrap();
        mac.update(format!("{}\0{}\0{}", scope, self.ip, self.h("user-agent")).as_bytes());
        hex::encode(mac.finalize().into_bytes())[..32].to_owned()
    }
}
fn reply(code: u16, mime: &str, body: impl Into<Bytes>) -> Response {
    (
        StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        [("content-type", mime.to_owned())],
        body.into(),
    )
        .into_response()
}
fn json_reply(code: u16, v: Value) -> Response {
    reply(code, "application/json", v.to_string())
}
fn set(r: &mut Response, k: &'static str, v: &str) {
    if let Ok(value) = v.parse() {
        r.headers_mut().insert(k, value);
    }
}
async fn handle(
    state: State<Arc<App>>,
    peer: ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let Some(t) = &state.0.tuner else {
        return process_hit(state, peer, request).await;
    };
    let visit = t.begin(request.uri().path().starts_with("/a/"));
    let executor = visit.executor();
    let task = async move {
        let r = process_hit(state, peer, request).await;
        visit.finish(r.status().is_server_error());
        r
    };
    if let Some(handle) = executor {
        handle
            .spawn(task)
            .await
            .unwrap_or_else(|_| json_reply(503, json!({"error":"unavailable"})))
    } else {
        task.await
    }
}

async fn process_hit(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let start = app.cgi_start.unwrap_or_else(Instant::now);
    let (parts, body) = request.into_parts();
    // A local TLS proxy must overwrite X-Real-IP. Ignore arbitrary forwarding chains.
    let ip = if app.trust_proxy {
        header(&parts.headers, "x-real-ip")
            .parse()
            .unwrap_or(peer.ip())
    } else {
        peer.ip()
    };
    let referer = analytics::referer(header(&parts.headers, "referer"));
    let mut h = Hit {
        ip,
        referer,
        last: start,
        method: parts.method,
        uri: parts.uri,
        headers: parts.headers,
        protocol: format!("{:?}", parts.version),
        kind: "other".into(),
        path: "/[other]".into(),
        home: false,
        pixel: None,
        detail: json!({}),
        t: json!({}),
        nonce: id(),
    };
    let answer = match tokio::time::timeout(Duration::from_secs(5), to_bytes(body, 4096)).await {
        Err(_) => Err(408),
        Ok(Err(_)) => Err(413),
        Ok(Ok(buf)) => route(&app, &mut h, &buf).await,
    };
    let mut r = answer.unwrap_or_else(|status| json_reply(status, json!({"error":"unavailable"})));
    let rid = id()[..32].to_owned();
    h.tick("render");
    h.t["total"] = json!(start.elapsed().as_secs_f64() * 1000.);
    let now = Utc::now().timestamp_millis();
    let status = r.status().as_u16();
    let bytes = if h.method == Method::HEAD {
        0
    } else {
        r.headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or_else(|| {
                axum::body::HttpBody::size_hint(r.body())
                    .exact()
                    .unwrap_or(0)
            })
    };
    let mut entry = json!({"request_id":rid,"at_ms":now-start.elapsed().as_millis() as i64,"stack":"C","method":h.method.as_str(),"path":h.path,"kind":h.kind,"status":status,"bytes":bytes,"worker":app.worker,"t":h.t,"ip":ip.to_string(),"ua":h.h("user-agent").chars().take(4096).collect::<String>(),"language":h.h("accept-language"),"protocol":h.protocol,"referrer_host":h.referer,"host":app.host});
    entry
        .as_object_mut()
        .unwrap()
        .extend(std::mem::take(h.detail.as_object_mut().unwrap()));
    let log = entry.to_string();
    let trace =
        json!({"at":now,"status":status,"worker":app.worker,"t":h.t.to_string()}).to_string();
    // Only Redis needs encoded dimensions. The local writer receives the
    // owned object and log directly, without a JSON round trip.
    let stored = if let Storage::Local(store) = &app.storage {
        let dims = entry["dimensions"].take();
        let op = if h.home {
            "home"
        } else if h.pixel.is_some() {
            "pixel"
        } else {
            "log"
        };
        let mut args = vec![op.into(), "C".into(), h.kind.clone(), log, trace];
        if let Some((tag, point)) = &h.pixel {
            args.extend([
                h.member(&app, tag),
                point.clone(),
                h.member(&app, "new-project"),
            ]);
        } else if h.home {
            args.push(h.member(&app, "@"));
        }
        store.submit(args, dims).await
    } else if h.home {
        app.store(&[
            "home",
            "C",
            "page",
            &log,
            &trace,
            &entry["dimensions"].to_string(),
            &h.member(&app, "@"),
        ])
        .await
    } else if let Some((tag, point)) = &h.pixel {
        app.store(&[
            "pixel",
            "C",
            &h.kind,
            &log,
            &trace,
            &entry["dimensions"].to_string(),
            &h.member(&app, tag),
            point,
            &h.member(&app, "new-project"),
        ])
        .await
    } else {
        app.store(&["log", "C", &h.kind, &log, &trace]).await
    };
    match stored {
        Err(_) => {
            r = json_reply(503, json!({"error":"unavailable"}));
            set(&mut r, "x-request-lost", "1");
        }
        Ok(v) => {
            if h.pixel.is_some() && v != 200 {
                r = reply(v.as_u64().unwrap_or(503) as u16, "image/gif", "");
            }
            set(&mut r, "x-counting-id", &rid);
        }
    }
    h.tick("ledgercommit");
    h.t["full"] = json!(start.elapsed().as_secs_f64() * 1000.);
    set(
        &mut r,
        "server-timing",
        &h.t.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| format!("{};dur={:.4}", k, v.as_f64().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", "),
    );
    set(&mut r, "x-instance", &app.worker);
    if !r.headers().contains_key("cache-control") {
        set(&mut r, "cache-control", "private, no-store");
    }
    set(
        &mut r,
        "content-security-policy",
        &format!(
            "default-src 'none'; connect-src 'self'; img-src 'self' data:; script-src 'nonce-{}'; style-src 'self' 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
            h.nonce
        ),
    );
    set(&mut r, "x-content-type-options", "nosniff");
    set(&mut r, "referrer-policy", "same-origin");
    set(&mut r, "x-robots-tag", "noindex, nofollow");
    if h.uri.path() == "/error" {
        set(&mut r, "access-control-allow-origin", "*");
        set(&mut r, "access-control-allow-methods", "POST, OPTIONS");
        set(&mut r, "access-control-allow-headers", "Content-Type");
    }
    r
}
async fn route(app: &Arc<App>, h: &mut Hit, body: &[u8]) -> Result<Response> {
    let path = h.uri.path().to_owned();
    if env::var_os("GATEWAY_INTERFACE").is_some()
        && !matches!(env::var("HTTPS").as_deref(), Ok("on" | "1"))
    {
        return Err(403);
    }
    if h.h("host") != app.host {
        return Err(400);
    }
    h.tick("init");
    if path == "/error" {
        h.path = path;
        h.kind = "telemetry".into();
        return access::event(app, h, body).await;
    }
    if path == "/api/presence" {
        h.kind = "presence".into();
        h.path = path;
        return portal::presence(app, h).await;
    }
    let api = path.starts_with("/api/data/");
    let page = if api { &path[9..] } else { &path };
    let tag = page
        .strip_prefix("/r/")
        .map(|s| s.strip_suffix('/').unwrap_or(s))
        .filter(|s| valid(s, 64));
    if let Some(tag) = tag {
        h.path = path.clone();
        h.kind = "report".into();
        if !api && h.method == Method::POST {
            return access::post(app, h, tag, body).await;
        }
    }
    if h.method != Method::GET && h.method != Method::HEAD {
        return Err(405);
    }
    if let Some(project) = path.strip_prefix("/card/").and_then(|v| v.strip_suffix(".svg")) {
        h.kind = "card".into();
        h.path = path.clone();
        return card::render(app, h, project).await;
    }
    if api {
        if tag.is_none() && !matches!(page, "/overview" | "/performance") {
            return Err(404);
        }
        h.path = path.clone();
        h.kind = "data".into();
        return dashboard::render(app, h, tag, true).await;
    }
    if path == "/api/ip" {
        h.path = path;
        h.kind = "ip".into();
        return portal::lookup(app, h).await;
    }
    if path == "/api/ip/credits" {
        h.path = path;
        return Ok(reply(
            200,
            "text/html; charset=utf-8",
            portal::UI["credits.html"].clone(),
        ));
    }
    if matches!(page, "/atlas24.json" | "/world.json")
        || page.starts_with("/regions/")
        || page.starts_with("/assets/")
    {
        h.path = path;
        return portal::file(app, h);
    }
    if let Some(img) = path
        .strip_prefix("/a/")
        .and_then(|x| x.strip_suffix(".gif").or_else(|| x.strip_suffix(".jpg")))
    {
        let (tag, point) = match img.split_once('/') {
            Some((a, b)) if valid(b, 48) => (a, b),
            None => (img, ""),
            _ => return Err(404),
        };
        if !valid(tag, 64) {
            return Err(404);
        }
        h.path = path.clone();
        if h.method == Method::HEAD {
            h.kind = "image-head".into();
        } else {
            h.kind = format!("image:{}:~{}", tag, h.referer);
            analytics::dimensions(app, h);
            h.pixel = Some((tag.into(), point.into()));
        }
        let mut res=reply(200,"image/gif",hex::decode("47494638396101000100800000000000ffffff21f90401000000002c00000000010001000002024401003b").unwrap());
        set(&mut res, "cross-origin-resource-policy", "cross-origin");
        return Ok(res);
    }
    if tag.is_none() && !matches!(path.as_str(), "/" | "/index.php" | "/performance") {
        return Err(404);
    }
    h.path = path.clone();
    dashboard::render(app, h, tag, false).await
}
