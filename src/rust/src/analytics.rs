use super::*;
use std::path::Path;
pub struct Geo {
    tables: HashMap<String, memmap2::Mmap>,
    classes: Value,
    pub city: Value,
    pub feed: Value,
}
fn row<'a>(data: &'a [u8], ip: &[u8], size: usize, ranges: bool) -> Option<&'a [u8]> {
    let n = ip.len();
    let width = size + if ranges { 2 * n } else { n };
    let (mut lo, mut hi) = (0, data.len() / width);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let end = (mid + 1) * width - size;
        if &data[end - n..end] < ip {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    let r = data.get(lo * width..(lo + 1) * width)?;
    if ranges && &r[..n] > ip {
        return None;
    }
    Some(&r[width - size..])
}
impl Geo {
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        let mut tables = HashMap::new();
        for name in [
            "country4",
            "country6",
            "as4",
            "as6",
            "as-org",
            "cities24",
            "signals23",
        ] {
            let file = dir.join(format!("{name}.bin"));
            if file.exists() {
                // SAFETY: indexes are immutable. Updaters must replace files atomically,
                // never truncate or write into an existing mapped file.
                let input = fs::File::open(file)?;
                let map = unsafe { memmap2::Mmap::map(&input)? };
                tables.insert(name.to_string(), map);
            }
        }
        let meta = |k: &str| {
            tables
                .get(k)
                .and_then(|b| serde_json::from_slice::<Value>(b.get(..1024)?).ok())
                .unwrap_or(Value::Null)
        };
        Ok(Self {
            classes: serde_json::from_str(include_str!("../../shared/networks.json"))?,
            city: meta("cities24"),
            feed: meta("signals23"),
            tables,
        })
    }
    fn range(&self, key: &str, ip: &[u8], size: usize, meta: &Value) -> Option<&[u8]> {
        let m = &meta[if ip.len() == 4 { "4" } else { "6" }];
        let start = usize::try_from(m[0].as_u64()?).ok()?;
        let length = usize::try_from(m[1].as_u64()?)
            .ok()?
            .checked_mul(2 * ip.len() + size)?;
        row(
            self.tables.get(key)?.get(start..)?.get(..length)?,
            ip,
            size,
            true,
        )
    }
    fn city(&self, ip: &[u8]) -> Option<&str> {
        let code = u16::from_be_bytes(self.range("cities24", ip, 2, &self.city)?.try_into().ok()?);
        let off = self.city["dict"]
            .as_u64()?
            .checked_add(u64::from(code) * 96)? as usize;
        let s = self.tables.get("cities24")?.get(off..)?.get(..96)?;
        std::str::from_utf8(s).ok()?.split('\0').next()
    }
    fn signal(&self, ip: &[u8]) -> Option<&str> {
        let code = self.range("signals23", ip, 1, &self.feed)?[0];
        let (s, ttl, key) = match code {
            1 => ("vpnRange", 604800, "updated"),
            2 => ("proxyIP", 21600, "updated"),
            3 => ("relay", 604800, "apple"),
            _ => return None,
        };
        (Utc::now()
            .timestamp()
            .saturating_sub(self.feed[key].as_i64()?)
            < ttl)
            .then_some(s)
    }
    pub fn network(&self, key: &[u8]) -> (&str, Value) {
        let asn = self.asn(key).unwrap_or("");
        let class = self.classes[asn
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_start_matches("AS")]
        .as_str()
        .unwrap_or("unknown");
        let privacy = matches!(class, "proxy" | "vpn");
        let access = if privacy { "unknown" } else { class };
        let exit = self
            .signal(key)
            .unwrap_or(if privacy { class } else { "none" });
        (asn, json!({"access":access,"exit":exit}))
    }
    fn asn(&self, ip: &[u8]) -> Option<&str> {
        let b = self.tables.get(if ip.len() == 4 { "as4" } else { "as6" })?;
        let off = u32::from_be_bytes(row(b, ip, 4, false)?.try_into().ok()?) as usize;
        if off == 0 {
            return None;
        }
        let b = self.tables.get("as-org")?.get(off..)?;
        std::str::from_utf8(b.get(1..=usize::from(*b.first()?))?).ok()
    }
}
pub fn domain(s: &str) -> bool {
    let suffix = s.rsplit('.').next().unwrap_or("");
    s.len() <= 253
        && s.contains('.')
        && suffix.len() >= 2
        && suffix.bytes().all(|c| c.is_ascii_lowercase())
        && !matches!(
            suffix,
            "local" | "localhost" | "internal" | "lan" | "home" | "invalid"
        )
        && s.split('.').all(|x| {
            !x.is_empty()
                && x.len() <= 63
                && !x.starts_with('-')
                && !x.ends_with('-')
                && x.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}
pub fn referer(s: &str) -> String {
    if s.len() <= 4096
        && !s.bytes().any(|c| c <= 32 || c == 127 || c == 92)
        && let Ok(u) = Url::parse(s)
        && matches!(u.scheme(), "http" | "https")
        && u.username().is_empty()
        && u.password().is_none()
        && let Some(host) = u.domain()
    {
        let host = host.trim_end_matches('.');
        if domain(host) {
            return host.to_owned();
        }
    }
    "none".to_owned()
}
pub fn dimensions(app: &App, h: &mut Hit) -> Value {
    let ip = match h.ip {
        IpAddr::V4(v) => v.octets().to_vec(),
        IpAddr::V6(v) => v.octets().to_vec(),
    };
    let g = &app.geo;
    let country = g
        .tables
        .get(if ip.len() == 4 {
            "country4"
        } else {
            "country6"
        })
        .and_then(|d| row(d, &ip, 2, false))
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("ZZ");
    h.tick("geo");
    let asn = g.asn(&ip).unwrap_or("");
    let class = g.classes[asn
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches("AS")]
    .as_str()
    .unwrap_or("unknown");
    h.tick("asn");
    let ua = h.h("user-agent").to_ascii_lowercase();
    let has = |list: &str| list.split('|').any(|s| ua.contains(s));
    let traffic = if ["purpose", "sec-purpose"]
        .iter()
        .any(|k| matches!(h.h(k), "prefetch" | "prerender"))
    {
        "prefetch"
    } else if has("imageproxy|mailproxy|yahooproxy|outlook-ios-android|gmx.com/proxy") {
        "proxy"
    } else if has(
        "bot|crawl|spider|headless|preview|lighthouse|uptime|curl|wget|python-|go-http-client|httpclient|scrapy|postmanruntime|node-fetch|axios|playwright|puppeteer|feedfetcher",
    ) {
        "bot"
    } else if ua.is_empty() {
        "unknown"
    } else {
        "ordinary"
    };
    let auto = matches!(traffic, "bot" | "proxy" | "prefetch");
    let classify = |list: &[(&str, &'static str)]| {
        list.iter()
            .find(|(k, _)| has(k))
            .map(|x| x.1)
            .unwrap_or("其他")
    };
    let browser = classify(&[
        ("micromessenger", "微信"),
        ("edg", "Edge"),
        ("opr/", "Opera"),
        ("firefox|fxios", "Firefox"),
        ("chrome|crios", "Chrome"),
        ("safari", "Safari"),
    ]);
    let os = classify(&[
        ("iphone|ipad|ipod", "iOS"),
        ("android", "Android"),
        ("cros", "ChromeOS"),
        ("windows", "Windows"),
        ("mac os|macintosh", "macOS"),
        ("linux", "Linux"),
    ]);
    let device = if auto {
        "自动化"
    } else if has("ipad|tablet") || has("android") && !has("mobile") {
        "平板"
    } else {
        classify(&[
            ("mobile|android|iphone", "手机"),
            ("windows|x11|macintosh|linux|cros", "电脑"),
        ])
    };
    let source = match h.referer.as_str() {
        "none" => "直接访问",
        x if Some(x)
            == Url::parse(&app.origin)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .as_deref() =>
        {
            "本站"
        }
        x if x == "google.com" || x.ends_with(".google.com") => "Google",
        x if x == "baidu.com" || x.ends_with(".baidu.com") => "百度",
        x if x == "github.com" || x.ends_with(".github.com") => "GitHub",
        _ => "其他",
    };
    let language = match h
        .h("accept-language")
        .split(['-', ',', ';', '_'])
        .next()
        .unwrap_or("")
    {
        "zh" => "中文",
        "en" => "英语",
        "fr" => "法语",
        "de" => "德语",
        "es" => "西班牙语",
        "ja" => "日语",
        "ko" => "韩语",
        "ru" => "俄语",
        "pt" => "葡萄牙语",
        "it" => "意大利语",
        "ar" => "阿拉伯语",
        "hi" => "印地语",
        "vi" => "越南语",
        "nl" => "荷兰语",
        "id" => "印尼语",
        "" => "未提供",
        _ => "其他",
    };
    let params = parse(h.uri.query().unwrap_or("").as_bytes());
    let channel = match get(&params, "utm_medium").to_ascii_lowercase().as_str() {
        "cpc" | "ppc" | "paid" | "display" | "paid_social" => "付费推广",
        "email" | "newsletter" => "邮件",
        "social" | "social_media" => "社交",
        "organic" => "自然搜索",
        "referral" => "推荐链接",
        _ => "未标记",
    };
    let context = match h.h("sec-fetch-site") {
        "same-origin" => "同源",
        "same-site" => "同站",
        "cross-site" => "跨站",
        "none" => "直接打开",
        _ => "未提供",
    };
    h.tick("classify");
    let privacy = matches!(class, "vpn" | "proxy");
    let access = if privacy { "unknown" } else { class };
    let exit = g.signal(&ip).unwrap_or(if privacy {
        class
    } else if traffic == "proxy" {
        "fetch"
    } else {
        "none"
    });
    h.tick("link");
    let locality = if matches!(country, "CN" | "HK" | "MO" | "TW") {
        g.city(&ip).unwrap_or("").to_owned()
    } else if country == "ZZ" {
        String::new()
    } else if let Some([_, cc, area, place]) = portal::city(app, &ip)
        && cc == country
        && (!area.is_empty() || !place.is_empty())
        && !area.contains('|')
        && !place.contains('|')
    {
        format!(
            "{}|{}|{}",
            cc,
            if area.is_empty() { "—" } else { &area },
            place
        )
    } else {
        String::new()
    };
    h.tick("city");
    let time = Utc::now();
    let dims = json!({"country":country,"asn":asn,"traffic":traffic,"browser":browser,"os":os,"device":device,"language":language,"source":source,"channel":channel,"client":if auto{"疑似自动化"}else if ua.is_empty(){"未知"}else{"普通客户端"},"network":if ip.len()==4{"IPv4"}else{"IPv6"},"protocol":h.protocol,"transport":"HTTPS","context":context,"access":access,"exit":exit,"locality":locality,"day":time.format("%F").to_string(),"hour":time.format("%H").to_string(),"weekday":time.format("%u").to_string()});
    h.detail = json!({"dimensions":dims,"accept":h.h("accept"),"encoding":h.h("accept-encoding"),"platform":h.h("sec-ch-ua-platform"),"brands":h.h("sec-ch-ua"),"mobile":h.h("sec-ch-ua-mobile"),"fetch_mode":h.h("sec-fetch-mode"),"fetch_site":h.h("sec-fetch-site"),"view":params.contains_key("view")});
    h.tick("detail");
    dims
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domains() {
        assert_eq!(
            referer("https://www.example.org/private?code=42"),
            "www.example.org"
        );
        assert_eq!(referer("https://someone@example.org/"), "none");
        assert_eq!(referer("https://127.0.0.1/"), "none");
    }
    #[test]
    fn ranges() {
        let db = [1, 2, 3, 4, 65, 85, 255, 255, 255, 255, 90, 90];
        assert_eq!(row(&db, &[1, 2, 3, 4], 2, false), Some(&b"AU"[..]));
        assert_eq!(row(&db, &[1, 2, 3, 5], 2, false), Some(&b"ZZ"[..]));
        assert_eq!(row(&[], &[0; 16], 2, false), None);
    }
}
