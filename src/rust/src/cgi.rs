//! Optional one-request CGI adapter. Apache supplies the original REQUEST_URI.
use super::*;
use std::io::{self, Read};

pub async fn run(app: Arc<App>) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let remote: IpAddr = env::var("REMOTE_ADDR")?.parse()?;
    let method = env::var("REQUEST_METHOD")?.parse::<Method>()?;
    let uri = env::var("REQUEST_URI")?;
    let mut req = Request::builder().method(method.clone()).uri(uri);
    for (name, value) in env::vars_os() {
        let Some(k) = name.to_str() else { continue };
        let Some(v) = value.to_str() else { continue };
        if let Some(key) = k.strip_prefix("HTTP_") {
            let key = key.to_ascii_lowercase().replace('_', "-");
            if matches!(
                key.as_str(),
                "host"
                    | "cookie"
                    | "origin"
                    | "referer"
                    | "user-agent"
                    | "accept"
                    | "accept-encoding"
                    | "accept-language"
                    | "purpose"
                    | "sec-purpose"
                    | "sec-fetch-site"
                    | "sec-fetch-mode"
                    | "sec-ch-ua"
                    | "sec-ch-ua-platform"
                    | "sec-ch-ua-mobile"
                    | "x-counting-presence"
                    | "x-counting-tab"
            ) {
                req = req.header(key, v);
            }
        }
    }
    if let Ok(ct) = env::var("CONTENT_TYPE") {
        req = req.header("content-type", ct);
    }
    let len = env::var("CONTENT_LENGTH")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.parse::<u64>())
        .transpose()?
        .unwrap_or(0);
    let mut input = Vec::new();
    io::stdin().take(len.min(4097)).read_to_end(&mut input)?;
    let request = req.body(axum::body::Body::from(input))?;
    let response = handle(State(app), ConnectInfo(SocketAddr::new(remote, 0)), request).await;
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 8 * 1024 * 1024).await?;
    let mut output = io::stdout().lock();
    write!(output, "Status: {}\r\n", parts.status)?;
    for (name, value) in &parts.headers {
        if name != "content-length" {
            write!(output, "{}: {}\r\n", name, value.to_str()?)?;
        }
    }
    write!(output, "Content-Length: {}\r\n\r\n", bytes.len())?;
    if method != Method::HEAD {
        output.write_all(&bytes)?;
    }
    Ok(())
}
