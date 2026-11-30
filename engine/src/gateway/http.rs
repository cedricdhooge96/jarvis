//! The gateway's HTTP side: the built HUD as static files, the headers every answer carries,
//! and the Origin rule an upgrade must pass.
//!
//! A small handler, not tower-http's `ServeDir`: that one serves a symlink that points out of
//! its root, and the rule here is that nothing outside the root is ever served. The HUD loads
//! its clips with `fetch` and `decodeAudioData`, never a media element, so no `Range` support
//! is needed.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, HeaderMap,
    HeaderName, HeaderValue, ORIGIN, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};

use super::Listening;
use crate::domain::tailnet::Channel;

/// The CSP of every answer: `shell/tauri.conf.json`'s `csp` less the `ipc:` sources, which
/// only the Tauri window has, plus `frame-ancestors 'none'` (Ruling RB-7). A test holds it
/// equal to the Tauri config.
pub const CSP: &str = "default-src 'self'; img-src 'self' blob:; media-src 'self'; connect-src 'self'; style-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

/// `/` and `index.html`, and every file outside `assets/`: asked again each time, so a new
/// build is seen at once.
const NO_CACHE: &str = "no-cache";
/// `assets/`: Vite names each file by its content's hash, so it never changes.
const IMMUTABLE: &str = "max-age=31536000, immutable";

/// Puts the CSP and `nosniff` on every answer, a refusal or a 404 included.
pub(super) async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

/// A file of the web root, or `404`: never a folder (no listing), never a path out of the root
/// by `..` or by a symlink.
pub(super) async fn static_file(
    State(state): State<Arc<Listening>>,
    method: Method,
    uri: Uri,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(relative) = relative_path(uri.path()) else {
        return not_found();
    };
    let Some(file) = inside(&state.root, &relative).await else {
        return not_found();
    };
    let bytes = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::debug!(%error, "a web root file did not read");
            return not_found();
        }
    };
    let length = bytes.len();
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes)
    };
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(content_type(&relative)),
    );
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static(cache_control(&relative)),
    );
    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    response
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "not found").into_response()
}

/// The path of a request in the web root: `/` is `index.html`; a segment that is empty
/// (but a last one), `.`, `..`, led by `.`, or holds `\`, `:` or a NUL is none. Percent
/// escapes are not decoded: no file the HUD names has one, and `%2e%2e` stays a name.
fn relative_path(path: &str) -> Option<PathBuf> {
    let path = path.strip_prefix('/')?;
    if path.is_empty() {
        return Some(PathBuf::from("index.html"));
    }
    let mut relative = PathBuf::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment.starts_with('.') || segment.contains(['\\', ':', '\0']) {
            return None;
        }
        relative.push(segment);
    }
    // One more check that the parts are plain names, whatever the platform reads in them.
    relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        .then_some(relative)
}

/// `root.join(relative)` as a real path, when it is a regular file inside `root` (canonical)
/// once every symlink is followed.
async fn inside(root: &Path, relative: &Path) -> Option<PathBuf> {
    let real = tokio::fs::canonicalize(root.join(relative)).await.ok()?;
    if !real.starts_with(root) {
        return None;
    }
    let metadata = tokio::fs::metadata(&real).await.ok()?;
    metadata.is_file().then_some(real)
}

fn content_type(relative: &Path) -> &'static str {
    match relative
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn cache_control(relative: &Path) -> &'static str {
    match relative.components().next() {
        Some(Component::Normal(first)) if first == "assets" => IMMUTABLE,
        _ => NO_CACHE,
    }
}

/// Whether an upgrade to the gateway on `port` passes the Origin rule (spec §5.2, Ruling
/// RB-10): one `Origin`, an `http(s)` origin whose host and port equal `X-Forwarded-Host` when
/// there is one, else `Host`, both read alike (lower case, the default port of the Origin's
/// scheme dropped: a proxy may forward `name:443` for `https://name`); and with no
/// `X-Forwarded-Host`, `Host` a loopback name with the gateway's port, which ends DNS
/// rebinding for direct access. A header sent twice, or a comma-joined `X-Forwarded-Host`,
/// is refused.
///
/// On the Tailscale-only channel (user-flow P6, T3) no `Host` is loopback: Tailscale's `serve`
/// proxies the desktop's tailnet address there. The Origin must be `https://<the desktop's DNS
/// name>` (`dns_name`, the live Tailscale view's, its last dot dropped), or equal
/// `X-Forwarded-Host`, read as above.
pub(super) fn upgrade_allowed(
    headers: &HeaderMap,
    port: u16,
    channel: Channel,
    dns_name: Option<&str>,
) -> Result<(), &'static str> {
    let origin = one(headers, &ORIGIN)?.ok_or("an upgrade needs an Origin")?;
    let (origin, default_port) =
        origin_authority(origin).ok_or("the Origin is not an http(s) origin")?;
    let forwarded = HeaderName::from_static("x-forwarded-host");
    if channel == Channel::Socket {
        let named =
            dns_name.is_some_and(|name| authority(name.trim_end_matches('.'), ":443") == origin);
        if default_port == ":443" && named {
            return Ok(());
        }
        return match one(headers, &forwarded)? {
            Some(forwarded)
                if !forwarded.contains(',') && authority(forwarded, default_port) == origin =>
            {
                Ok(())
            }
            _ => Err("the Origin is not the desktop's Tailscale address"),
        };
    }
    if let Some(forwarded) = one(headers, &forwarded)? {
        if forwarded.contains(',') {
            return Err("the forwarded host is a list");
        }
        return if authority(forwarded, default_port) == origin {
            Ok(())
        } else {
            Err("the Origin is not the forwarded host")
        };
    }
    let host = authority(
        one(headers, &HOST)?.ok_or("an upgrade needs a Host")?,
        default_port,
    );
    let loopback = ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|name| host == format!("{name}:{port}"));
    if !loopback {
        return Err("the Host is not this machine's loopback at the gateway's port");
    }
    if host == origin {
        Ok(())
    } else {
        Err("the Origin is not the Host")
    }
}

/// The longest header value a log line carries: a hostile client cannot write more.
const SEEN_LIMIT: usize = 200;

/// What the Origin rule saw in header `name`, for the log of a refused upgrade: the value as
/// sent (cut at [`SEEN_LIMIT`] characters), `(absent)`, or how many times it was sent.
pub(super) fn seen_header(headers: &HeaderMap, name: &str) -> String {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return "(absent)".to_owned();
    };
    let more = values.count();
    if more > 0 {
        return format!("(sent {} times)", more + 1);
    }
    let text = String::from_utf8_lossy(first.as_bytes());
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(SEEN_LIMIT).collect();
    if chars.next().is_some() {
        format!("{kept}...")
    } else {
        kept
    }
}

/// The one value of header `name`, if any; a header sent twice, or not text, is refused.
fn one<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Result<Option<&'a str>, &'static str> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err("a header the Origin rule reads is sent twice");
    }
    value
        .to_str()
        .map(Some)
        .map_err(|_| "a header the Origin rule reads is not text")
}

/// A host and port as the rule compares them: trimmed, lower case, `default_port` (the
/// Origin's scheme's, as `:443`) dropped. The gateway's own port is at least 1024, so a
/// loopback `Host` keeps its port.
fn authority(text: &str, default_port: &str) -> String {
    let lower = text.trim().to_ascii_lowercase();
    match lower.strip_suffix(default_port) {
        Some(host) => host.to_owned(),
        None => lower,
    }
}

/// An `Origin`'s host and port as [`authority`] reads them, with its scheme's default port
/// (`:80` for `http`, `:443` for `https`: an origin behind `tailscale serve` is `https` on
/// 443); none for `null`, a scheme other than `http` and `https`, or anything past the
/// authority.
fn origin_authority(origin: &str) -> Option<(String, &'static str)> {
    let (rest, default_port) = if let Some(rest) = origin.strip_prefix("http://") {
        (rest, ":80")
    } else {
        (origin.strip_prefix("https://")?, ":443")
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return None;
    }
    Some((authority(rest, default_port), default_port))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use axum::http::HeaderMap;
    use serde_json::Value;

    use super::{
        CSP, cache_control, origin_authority, relative_path, seen_header, upgrade_allowed,
    };
    use crate::domain::tailnet::Channel;

    /// Ruling RB-7: the gateway's CSP is the Tauri window's less its `ipc:` sources, plus
    /// `frame-ancestors 'none'`.
    #[test]
    fn the_csp_is_the_tauri_windows_less_ipc_with_no_framing() {
        let config: Value =
            serde_json::from_str(include_str!("../../../shell/tauri.conf.json")).unwrap();
        let tauri = config["app"]["security"]["csp"].as_str().unwrap();
        let mut directives: Vec<String> = tauri
            .split(';')
            .map(|directive| {
                directive
                    .split_whitespace()
                    .filter(|source| *source != "ipc:" && !source.contains("://ipc.localhost"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        directives.push("frame-ancestors 'none'".to_owned());
        assert_eq!(CSP, directives.join("; "));
    }

    #[test]
    fn a_path_is_a_plain_name_under_the_root_or_none() {
        assert_eq!(relative_path("/"), Some(PathBuf::from("index.html")));
        assert_eq!(
            relative_path("/assets/index-Ab12.js"),
            Some(PathBuf::from("assets/index-Ab12.js"))
        );
        for refused in [
            "/../secret",
            "/assets/../../secret",
            "/./index.html",
            "/assets/",
            "//etc/passwd",
            "/.env",
            "/a\\..\\b",
            "/c:/x",
            "relative",
        ] {
            assert_eq!(relative_path(refused), None, "{refused}");
        }
    }

    #[test]
    fn only_assets_are_cached_for_good() {
        assert_eq!(
            cache_control(Path::new("assets/index-Ab12.js")),
            "max-age=31536000, immutable"
        );
        for fresh in ["index.html", "clips.json", "clips/attach.mp4", "assets.txt"] {
            assert_eq!(cache_control(Path::new(fresh)), "no-cache", "{fresh}");
        }
    }

    #[test]
    fn an_origins_authority_drops_its_schemes_default_port() {
        let host = |origin| origin_authority(origin).map(|(host, _)| host);
        assert_eq!(
            host("https://PC.example.ts.net:443").as_deref(),
            Some("pc.example.ts.net")
        );
        assert_eq!(
            host("http://127.0.0.1:18765").as_deref(),
            Some("127.0.0.1:18765")
        );
        assert_eq!(
            host("http://h:443").as_deref(),
            Some("h:443"),
            "443 is https's default, not http's"
        );
        for refused in ["null", "file://", "ws://x", "https://a/b", "https://u@h"] {
            assert_eq!(origin_authority(refused), None, "{refused}");
        }
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn the_origin_rule() {
        let port = 18765;
        for (allowed, pairs) in [
            (
                true,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("origin", "http://127.0.0.1:18765"),
                ],
            ),
            (
                true,
                vec![("host", "[::1]:18765"), ("origin", "http://[::1]:18765")],
            ),
            (
                true,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "pc.example.ts.net"),
                    ("origin", "https://pc.example.ts.net"),
                ],
            ),
            (false, vec![("host", "127.0.0.1:18765")]),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("origin", "http://localhost:18765"),
                ],
            ),
            (
                false,
                vec![
                    ("host", "evil.example:18765"),
                    ("origin", "http://evil.example:18765"),
                ],
            ),
            (
                false,
                vec![("host", "127.0.0.1:80"), ("origin", "http://127.0.0.1")],
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "pc.example.ts.net"),
                    ("x-forwarded-host", "evil.example"),
                    ("origin", "https://pc.example.ts.net"),
                ],
            ),
            (
                true,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "pc.example.ts.net"),
                    ("origin", "https://pc.example.ts.net:443"),
                ],
            ),
            // Only the Origin's own scheme's default port is dropped.
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "pc.example.ts.net"),
                    ("origin", "https://pc.example.ts.net:80"),
                ],
            ),
        ] {
            assert_eq!(
                upgrade_allowed(&headers(&pairs), port, Channel::Loopback, None).is_ok(),
                allowed,
                "{pairs:?}"
            );
        }
    }

    /// `X-Forwarded-Host` is read as the Origin is: lower case, the default port of the
    /// Origin's scheme dropped; a list is refused.
    #[test]
    fn the_forwarded_host_is_read_as_the_origin_is() {
        for (allowed, pairs) in [
            (
                true,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "Box.Example:443"),
                    ("origin", "https://box.example"),
                ],
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "box.example:8443"),
                    ("origin", "https://box.example"),
                ],
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "box.example:443"),
                    ("origin", "http://box.example"),
                ],
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "box.example, evil.example"),
                    ("origin", "https://box.example"),
                ],
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("x-forwarded-host", "box.example:443,box.example"),
                    ("origin", "https://box.example"),
                ],
            ),
        ] {
            assert_eq!(
                upgrade_allowed(&headers(&pairs), 18765, Channel::Loopback, None).is_ok(),
                allowed,
                "{pairs:?}"
            );
        }
    }

    /// T3 on the Tailscale-only channel: the Origin is the desktop's Tailscale address (its
    /// DNS name, the last dot dropped) or the forwarded host; a loopback Host passes nothing.
    #[test]
    fn the_origin_rule_on_the_channel() {
        let dns = Some("desk.tail-example.invalid.");
        for (allowed, pairs, dns) in [
            (
                true,
                vec![
                    ("host", "desk.tail-example.invalid"),
                    ("origin", "https://desk.tail-example.invalid"),
                ],
                dns,
            ),
            (
                true,
                vec![
                    ("host", "localhost"),
                    ("x-forwarded-host", "desk.tail-example.invalid"),
                    ("origin", "https://desk.tail-example.invalid"),
                ],
                None,
            ),
            (
                false,
                vec![
                    ("host", "127.0.0.1:18765"),
                    ("origin", "http://127.0.0.1:18765"),
                ],
                dns,
            ),
            (
                false,
                vec![
                    ("host", "desk.tail-example.invalid"),
                    ("origin", "http://desk.tail-example.invalid"),
                ],
                dns,
            ),
            (
                false,
                vec![
                    ("host", "desk.tail-example.invalid"),
                    ("origin", "https://evil.example"),
                ],
                dns,
            ),
            (
                false,
                vec![("origin", "https://desk.tail-example.invalid")],
                None,
            ),
        ] {
            assert_eq!(
                upgrade_allowed(&headers(&pairs), 18765, Channel::Socket, dns).is_ok(),
                allowed,
                "{pairs:?} {dns:?}"
            );
        }
    }

    #[test]
    fn a_seen_header_is_absent_single_repeated_or_cut() {
        let map = headers(&[("host", "a.example"), ("host", "b.example")]);
        assert_eq!(seen_header(&map, "origin"), "(absent)");
        assert_eq!(
            seen_header(&headers(&[("origin", "https://x.example")]), "origin"),
            "https://x.example"
        );
        assert_eq!(seen_header(&map, "host"), "(sent 2 times)");
        let long = "a".repeat(500);
        let cut = seen_header(&headers(&[("origin", &long)]), "origin");
        assert_eq!(cut, format!("{}...", "a".repeat(200)));
    }
}
