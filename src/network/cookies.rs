//! A cookie store for [`HttpRequest`](super::HttpRequest), following RFC 6265:
//! `Set-Cookie` from every response (redirects included) is kept, and the
//! matching cookies are sent back by host, path, expiry and `Secure`.
use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

/// Most cookies kept; the least recently used go first.
const MAX_COOKIES: usize = 3000;
/// Largest `name=value` kept, in bytes (RFC 6265 6.1 minimum).
const MAX_COOKIE_BYTES: usize = 4096;

/// Cookies shared by every request that uses this jar, like a browser
/// profile. Cheap to clone: clones share one store. Pass it with
/// [`HttpRequest::cookie_jar`](super::HttpRequest::cookie_jar); keep it across
/// launches with [`to_text`](Self::to_text) and [`from_text`](Self::from_text).
///
/// Each domain is trusted as given: there is no public-suffix list, so a
/// site may set a cookie for its parent domain (but never for a single
/// label such as `com`). `HttpOnly` is kept but has no meaning here: every
/// cookie is sent with HTTP requests, none is visible to scripts.
/// ```
/// use lutin_android_bridge::network::CookieJar;
/// let jar = CookieJar::new();
/// jar.store("https://example.com/login", "sid=abc; Path=/; Secure; HttpOnly");
/// assert_eq!(jar.header("https://example.com/account").as_deref(), Some("sid=abc"));
/// assert_eq!(jar.header("http://example.com/account"), None); // Secure
/// let saved = jar.to_text();
/// assert_eq!(CookieJar::from_text(&saved).len(), 1);
/// ```
#[doc(alias = "CookieManager")]
#[doc(alias = "CookieHandler")]
#[doc(alias = "cookie store")]
#[derive(Clone, Default)]
pub struct CookieJar(Arc<Mutex<Vec<Cookie>>>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cookie {
    name: String,
    value: String,
    /// Lowercase, without a leading dot.
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    http_only: bool,
    /// Unix seconds; `None` for a session cookie.
    expires: Option<i64>,
    created: u64,
    used: u64,
}

impl std::fmt::Debug for CookieJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Values are credentials; show only how many there are.
        f.debug_struct("CookieJar").field("len", &self.len()).finish_non_exhaustive()
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The parts of a request URL that cookies depend on.
struct Target<'a> {
    secure: bool,
    host: String,
    path: &'a str,
    ip: bool,
}

fn target(url: &str) -> Option<Target<'_>> {
    let (secure, host, _, _, resource) = super::url_parts(url).ok()?;
    let path = resource.split('?').next().unwrap_or("");
    let path = if path.starts_with('/') { path } else { "/" };
    Some(Target { secure, host: host.to_ascii_lowercase(), path, ip: host.parse::<std::net::IpAddr>().is_ok() })
}

impl CookieJar {
    /// An empty jar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep the cookie from one `Set-Cookie` value received from `url`.
    /// Invalid cookies, a `Domain` the host is not part of, and `Secure`
    /// cookies from `http://` are ignored, as a browser would. A cookie that
    /// is already expired deletes the stored one of the same name.
    pub fn store(&self, url: &str, set_cookie: &str) {
        let Some(target) = target(url) else { return };
        self.store_at(&target, set_cookie, now());
    }

    fn store_at(&self, target: &Target<'_>, line: &str, now: i64) {
        let Some(mut cookie) = parse(target, line, now) else { return };
        let mut cookies = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let tick = cookies.iter().map(|c| c.used).max().map_or(0, |n| n + 1);
        cookies.retain(|c| c.expires.is_none_or(|t| t > now));
        let same = cookies.iter().position(|c| c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path);
        if let Some(i) = same {
            let old = cookies.remove(i);
            cookie.created = old.created;
        } else {
            cookie.created = tick;
        }
        cookie.used = tick;
        if cookie.expires.is_some_and(|t| t <= now) {
            return;
        }
        cookies.push(cookie);
        while cookies.len() > MAX_COOKIES {
            let oldest = cookies.iter().enumerate().min_by_key(|(_, c)| c.used).map(|(i, _)| i).unwrap_or(0);
            cookies.remove(oldest);
        }
    }

    /// The `Cookie` header value for a request to `url`, or `None` when no
    /// stored cookie matches: longest paths first, then oldest first.
    pub fn header(&self, url: &str) -> Option<String> {
        self.header_at(&target(url)?, now())
    }

    fn header_at(&self, target: &Target<'_>, now: i64) -> Option<String> {
        let mut cookies = self.0.lock().unwrap_or_else(|e| e.into_inner());
        cookies.retain(|c| c.expires.is_none_or(|t| t > now));
        let tick = cookies.iter().map(|c| c.used).max().map_or(0, |n| n + 1);
        let mut chosen: Vec<&mut Cookie> = cookies
            .iter_mut()
            .filter(|c| {
                (!c.secure || target.secure)
                    && if c.host_only { c.domain == target.host } else { domain_match(&target.host, &c.domain, target.ip) }
                    && path_match(target.path, &c.path)
            })
            .collect();
        if chosen.is_empty() {
            return None;
        }
        chosen.sort_by(|a, b| b.path.len().cmp(&a.path.len()).then(a.created.cmp(&b.created)));
        let mut header = String::new();
        for cookie in chosen {
            cookie.used = tick;
            if !header.is_empty() {
                header.push_str("; ");
            }
            header.push_str(&cookie.name);
            header.push('=');
            header.push_str(&cookie.value);
        }
        Some(header)
    }

    /// Remove every cookie.
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// How many cookies are stored, expired ones included until next use.
    pub fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// True when no cookie is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every unexpired cookie, one per line, to save in an app file (for
    /// example with `native::AtomicFile`) and load with
    /// [`from_text`](Self::from_text). Session cookies are included; leave
    /// them out by clearing the jar's session state yourself if you want
    /// browser behavior. The text holds credentials: keep it in app storage.
    pub fn to_text(&self) -> String {
        let now = now();
        let cookies = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut text = String::new();
        for c in cookies.iter().filter(|c| c.expires.is_none_or(|t| t > now)) {
            let flag = |b: bool| if b { "1" } else { "0" };
            let expires = c.expires.map_or_else(|| "-".to_owned(), |t| t.to_string());
            text.push_str(&[c.domain.as_str(), flag(c.host_only), &c.path, flag(c.secure), flag(c.http_only), &expires, &c.name, &c.value].join("\t"));
            text.push('\n');
        }
        text
    }

    /// Load cookies saved by [`to_text`](Self::to_text). Lines that do not
    /// parse, and expired cookies, are skipped.
    pub fn from_text(text: &str) -> Self {
        let now = now();
        let mut cookies = Vec::new();
        for (tick, line) in text.lines().enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [domain, host_only, path, secure, http_only, expires, name, value] = parts[..] else { continue };
            let flag = |s: &str| match s {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            };
            let (Some(host_only), Some(secure), Some(http_only)) = (flag(host_only), flag(secure), flag(http_only)) else { continue };
            let expires = match expires {
                "-" => None,
                t => match t.parse::<i64>() {
                    Ok(t) if t > now => Some(t),
                    _ => continue,
                },
            };
            let valid = !domain.is_empty()
                && path.starts_with('/')
                && !name.is_empty()
                && [domain, path, name, value].iter().all(|s| !s.bytes().any(|b| b.is_ascii_control()))
                && name.len() + value.len() <= MAX_COOKIE_BYTES;
            if valid && cookies.len() < MAX_COOKIES {
                let tick = tick as u64;
                cookies.push(Cookie {
                    name: name.into(),
                    value: value.into(),
                    domain: domain.to_ascii_lowercase(),
                    host_only,
                    path: path.into(),
                    secure,
                    http_only,
                    expires,
                    created: tick,
                    used: tick,
                });
            }
        }
        Self(Arc::new(Mutex::new(cookies)))
    }
}

/// RFC 6265 5.1.3.
fn domain_match(host: &str, domain: &str, ip: bool) -> bool {
    host == domain || (!ip && host.len() > domain.len() && host.ends_with(domain) && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// RFC 6265 5.1.4.
fn path_match(request: &str, cookie: &str) -> bool {
    request == cookie
        || (request.starts_with(cookie) && (cookie.ends_with('/') || request.as_bytes().get(cookie.len()) == Some(&b'/')))
}

/// RFC 6265 5.1.4 default-path.
fn default_path(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].into(),
    }
}

/// RFC 6265 5.2 and 5.3, without a public-suffix list.
fn parse(target: &Target<'_>, line: &str, now: i64) -> Option<Cookie> {
    let mut parts = line.split(';');
    let (name, value) = parts.next()?.split_once('=')?;
    let (name, value) = (name.trim_matches([' ', '\t']), value.trim_matches([' ', '\t']));
    let bad = |s: &str| s.bytes().any(|b| b.is_ascii_control() || b == b';');
    if name.is_empty() || bad(name) || bad(value) || name.len() + value.len() > MAX_COOKIE_BYTES {
        return None;
    }
    let mut cookie = Cookie {
        name: name.into(),
        value: value.into(),
        domain: target.host.clone(),
        host_only: true,
        path: default_path(target.path),
        secure: false,
        http_only: false,
        expires: None,
        created: 0,
        used: 0,
    };
    let mut max_age = None;
    let mut expires = None;
    let mut domain = None;
    for attribute in parts {
        let (key, value) = attribute.split_once('=').unwrap_or((attribute, ""));
        let (key, value) = (key.trim_matches([' ', '\t']), value.trim_matches([' ', '\t']));
        match key.to_ascii_lowercase().as_str() {
            "expires" => expires = parse_date(value).or(expires),
            "max-age" => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    // Overflow clamps to the far future or the past.
                    let seconds = value.parse::<i64>().unwrap_or(if value.starts_with('-') { i64::MIN } else { i64::MAX });
                    max_age = Some(if seconds <= 0 { i64::MIN } else { now.saturating_add(seconds) });
                }
            }
            "domain" if !value.is_empty() => domain = Some(value.strip_prefix('.').unwrap_or(value).to_ascii_lowercase()),
            "path" => cookie.path = if value.starts_with('/') { value.into() } else { default_path(target.path) },
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            _ => {}
        }
    }
    cookie.expires = max_age.or(expires);
    match domain {
        Some(domain) if domain != target.host => {
            // A single label (com, localhost) could reach every site under it.
            if !domain_match(&target.host, &domain, target.ip) || !domain.contains('.') || domain.ends_with('.') {
                return None;
            }
            cookie.domain = domain;
            cookie.host_only = false;
        }
        Some(_) => cookie.host_only = false,
        None => {}
    }
    if cookie.secure && !target.secure {
        return None;
    }
    Some(cookie)
}

/// RFC 6265 5.1.1 cookie-date, as Unix seconds.
fn parse_date(text: &str) -> Option<i64> {
    let delimiter = |c: char| matches!(c, '\t' | ' '..='/' | ';'..='@' | '['..='`' | '{'..='~');
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for token in text.split(delimiter).filter(|t| !t.is_empty()) {
        let digits = |t: &str, min: usize, max: usize| {
            let n = t.bytes().take_while(u8::is_ascii_digit).count();
            (min..=max).contains(&n).then(|| t[..n].parse::<u32>().ok()).flatten()
        };
        if time.is_none() {
            let mut fields = token.splitn(3, ':');
            if let (Some(h), Some(m), Some(s)) = (fields.next(), fields.next(), fields.next()) {
                let whole = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| digits(t, 1, 2)).flatten();
                if let (Some(h), Some(m), Some(s)) = (whole(h), whole(m), digits(s, 1, 2)) {
                    time = Some((h, m, s));
                    continue;
                }
            }
        }
        if day.is_none() {
            if let Some(d) = digits(token, 1, 2) {
                day = Some(d);
                continue;
            }
        }
        if month.is_none() && token.len() >= 3 {
            let names = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
            if let Some(m) = names.iter().position(|n| token.get(..3).is_some_and(|t| t.eq_ignore_ascii_case(n))) {
                month = Some(m as u32 + 1);
                continue;
            }
        }
        if year.is_none() {
            if let Some(y) = digits(token, 2, 4) {
                year = Some(y);
            }
        }
    }
    let (h, m, s) = time?;
    let (day, month, mut year) = (day?, month?, year?);
    if (70..=99).contains(&year) {
        year += 1900;
    } else if year <= 69 {
        year += 2000;
    }
    if !(1..=31).contains(&day) || year < 1601 || h > 23 || m > 59 || s > 59 {
        return None;
    }
    let days_in_month = [31, if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day > days_in_month[month as usize - 1] {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let (y, mo, d) = (i64::from(year) - i64::from(month <= 2), i64::from(month), i64::from(day));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + i64::from(h * 3600 + m * 60 + s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(url: &str) -> Target<'_> {
        target(url).unwrap()
    }

    #[test]
    fn parses_cookie_dates_like_browsers() {
        assert_eq!(parse_date("Wed, 21 Oct 2015 07:28:00 GMT"), Some(1_445_412_480));
        assert_eq!(parse_date("Wednesday, 21-Oct-15 07:28:00 GMT"), Some(1_445_412_480));
        assert_eq!(parse_date("Wed Oct 21 07:28:00 2015"), Some(1_445_412_480));
        assert_eq!(parse_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(parse_date("29 Feb 2024 12:00:00"), Some(1_709_208_000));
        for bad in ["", "Wed, 21 Oct 2015", "31 Feb 2015 00:00:00", "21 Foo 2015 07:28:00", "21 Oct 1600 07:28:00", "21 Oct 2015 24:00:00"] {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn matches_host_path_and_secure_and_orders_longest_path_first() {
        let jar = CookieJar::new();
        let now = 1_000;
        jar.store_at(&at("https://www.example.com/a/b/page"), "dir=1", now);
        jar.store_at(&at("https://www.example.com/a/b/page"), "root=2; Path=/", now);
        jar.store_at(&at("https://www.example.com/"), "wide=3; Domain=.Example.com", now);
        jar.store_at(&at("https://www.example.com/"), "safe=4; Secure", now);
        let header = |url: &str| jar.header_at(&at(url), now);
        assert_eq!(header("https://www.example.com/a/b/c").as_deref(), Some("dir=1; root=2; wide=3; safe=4"));
        assert_eq!(header("http://www.example.com/a/bc").as_deref(), Some("root=2; wide=3"));
        assert_eq!(header("https://api.example.com/").as_deref(), Some("wide=3"));
        assert_eq!(header("https://example.com/").as_deref(), Some("wide=3"));
        assert_eq!(header("https://badexample.com/"), None);
        assert_eq!(header("https://www.example.com:8443/a/b/").as_deref(), Some("dir=1; root=2; wide=3; safe=4"), "ports are ignored");
    }

    #[test]
    fn refuses_foreign_domains_single_labels_and_secure_from_http() {
        let jar = CookieJar::new();
        let host = at("http://www.example.com/");
        for line in ["a=1; Domain=other.com", "a=1; Domain=com", "a=1; Domain=ample.com", "a=1; Secure", "novalue", "=x", "a=b\u{1}"] {
            jar.store_at(&host, line, 0);
        }
        assert!(jar.is_empty());
        jar.store_at(&at("https://10.0.0.1/"), "ip=1; Domain=0.0.1", 0);
        assert!(jar.is_empty(), "an IP address is matched only exactly");
        jar.store_at(&at("https://10.0.0.1/"), "ip=1; Domain=10.0.0.1", 0);
        assert_eq!(jar.header_at(&at("https://10.0.0.1/"), 0).as_deref(), Some("ip=1"));
    }

    #[test]
    fn expires_replaces_and_deletes() {
        let jar = CookieJar::new();
        let site = at("https://example.com/");
        jar.store_at(&site, "a=1; Max-Age=10; Expires=Thu, 01 Jan 1970 00:00:01 GMT", 100);
        assert_eq!(jar.header_at(&site, 109).as_deref(), Some("a=1"), "Max-Age wins over Expires");
        assert_eq!(jar.header_at(&site, 110), None);
        jar.store_at(&site, "b=1", 100);
        jar.store_at(&site, "c=1", 100);
        jar.store_at(&site, "b=2", 100);
        assert_eq!(jar.header_at(&site, 100).as_deref(), Some("b=2; c=1"), "a replaced cookie keeps its place");
        jar.store_at(&site, "b=; Max-Age=0", 100);
        assert_eq!(jar.header_at(&site, 100).as_deref(), Some("c=1"));
        jar.store_at(&site, "c=1; Expires=Thu, 01 Jan 1970 00:00:00 GMT", 100);
        assert!(jar.is_empty());
    }

    #[test]
    fn round_trips_through_text_and_bounds_size() {
        let jar = CookieJar::new();
        jar.store("https://example.com/p/q", "s=v; Path=/p; Secure; HttpOnly; Max-Age=3600");
        jar.store("https://example.com/", "session=1; Domain=example.com");
        let copy = CookieJar::from_text(&jar.to_text());
        assert_eq!(copy.0.lock().unwrap().iter().map(|c| (c.name.clone(), c.secure, c.http_only, c.host_only)).collect::<Vec<_>>(),
            [("s".into(), true, true, true), ("session".into(), false, false, false)]);
        assert_eq!(CookieJar::from_text("bad\nexample.com\t1\t/\t0\t0\t1\ta\tb\n").len(), 0, "expired or malformed lines are skipped");
        let big = format!("k={}", "x".repeat(MAX_COOKIE_BYTES));
        jar.store("https://example.com/", &big);
        assert_eq!(jar.len(), 2);
        let many = CookieJar::new();
        for i in 0..MAX_COOKIES + 5 {
            many.store_at(&at("https://example.com/"), &format!("c{i}=1"), 0);
        }
        assert_eq!(many.len(), MAX_COOKIES);
        assert!(!many.header_at(&at("https://example.com/"), 0).unwrap().contains("c0="), "the least recently used goes first");
    }
}
