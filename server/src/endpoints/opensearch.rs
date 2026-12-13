use axum::http::{header, StatusCode};
use axum::response::IntoResponse;

use crate::structs::*;

// The description browsers fetch from the frontend's <link rel="search"> (frontend/src/app/layout.tsx) to offer
// Lighthouse as a search engine. Its search URL has to be absolute, so it's built from the address the request came in
// on.
pub async fn opensearch(headers: Headers) -> impl IntoResponse {
    let Some(origin) = request_origin(&headers) else {
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "text/plain".to_string())],
            "No headers.origin or headers.host provided.".to_string(),
        );
    };

    (StatusCode::OK, [(header::CONTENT_TYPE, "application/opensearchdescription+xml".to_string())], r#"<?xml version="1.0" encoding="utf-8"?>
<OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
<ShortName>Lighthouse</ShortName>
<Description>Search Lighthouse</Description>
<InputEncoding>UTF-8</InputEncoding>
<LongName>Lighthouse</LongName>
<Image width="16" height="16" type="image/x-icon">%DOMAIN%/favicon.ico</Image>
<Url type="text/html" method="get" template="%DOMAIN%/query/?q={searchTerms}"/>
</OpenSearchDescription>"#.to_string().replace("%DOMAIN%", &origin))
}

// The scheme://host[:port] the browser used to reach us. Behind a proxy (NGINX) that's from its X-Forwarded-* headers;
// otherwise the Origin or Host header. Joined repeated headers (main.rs) are cut to their first value.
fn request_origin(headers: &Headers) -> Option<String> {
    let get = |name: &str| headers.headers_map.get(name).and_then(|value| value.split(',').next()).map(|value| value.trim().to_string());

    let mut url = if let Some(host) = get("x-forwarded-host") {
        // A proxy that doesn't say otherwise is assumed to be terminating TLS. x-forwarded-schema is what this used to
        // read, before the standard x-forwarded-proto.
        let scheme = get("x-forwarded-proto").or_else(|| get("x-forwarded-schema")).unwrap_or("https".to_string());
        let mut url = url::Url::parse(&format!("{}://{}", scheme, host)).ok()?;
        // Only when the forwarded host doesn't already have one.
        if url.port().is_none() {
            if let Some(port) = get("x-forwarded-port").and_then(|port| port.parse::<u16>().ok()) {
                url.set_port(Some(port)).ok()?;
            }
        }
        url
    } else if let Some(origin) = get("origin") {
        url::Url::parse(&origin).ok()?
    } else if let Some(host) = get("host") {
        // Straight to this server, which only speaks plain HTTP (it used to assume https here, so the search URL
        // didn't work without a proxy).
        url::Url::parse(&format!("http://{}", host)).ok()?
    } else {
        return None;
    };

    if url.scheme() != "http" && url.scheme() != "https" {
        url.set_scheme("https").ok()?;
    }

    // Leaves out the scheme's default port, and can't contain anything that would break out of the XML.
    match url.origin() {
        url::Origin::Tuple(..) => Some(url.origin().ascii_serialization()),
        url::Origin::Opaque(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn origin(headers: &[(&str, &str)]) -> Option<String> {
        let headers_map: HashMap<String, String> = headers.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        request_origin(&Headers { headers_map })
    }

    #[test]
    fn request_origin_from_headers() {
        assert_eq!(origin(&[("host", "localhost:4459")]).as_deref(), Some("http://localhost:4459"));
        assert_eq!(origin(&[("origin", "https://search.example"), ("host", "localhost:4459")]).as_deref(), Some("https://search.example"));
        assert_eq!(origin(&[("x-forwarded-host", "search.example"), ("host", "localhost:4459")]).as_deref(), Some("https://search.example"));
        assert_eq!(origin(&[("x-forwarded-host", "search.example"), ("x-forwarded-proto", "https"), ("x-forwarded-port", "443")]).as_deref(), Some("https://search.example"));
        // Next's dev server proxying it (frontend/next.config.ts), whose forwarded host already has the port.
        assert_eq!(origin(&[("x-forwarded-host", "localhost:5454"), ("x-forwarded-proto", "https"), ("x-forwarded-port", "5454"), ("host", "localhost:4459")]).as_deref(), Some("https://localhost:5454"));
        assert_eq!(origin(&[("x-forwarded-host", "search.example, proxy.internal"), ("x-forwarded-proto", "https, http")]).as_deref(), Some("https://search.example"));
        assert_eq!(origin(&[("host", "\"><evil")]), None);
        assert_eq!(origin(&[]), None);
    }
}
