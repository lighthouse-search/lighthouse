// Who can use the instance and join it, from [access] in the config:
//
//   [access]
//   require_signin = false   # true: searching (and every other API) only for signed-in people. Signing in, signing
//                            #       up, resetting a password and the crawler endpoints (which have their own
//                            #       authentication) stay open.
//   allow_signup = true      # false: no new accounts from the signup page (create them with the CLI: create-account).

use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::responses::*;
use crate::CONFIG_VALUE;

// Signed request bodies are read into memory to check their Content-Digest, so they're capped.
const MAX_SIGNED_BODY_BYTES: usize = 16 * 1024 * 1024;

pub fn require_signin() -> bool {
    CONFIG_VALUE.access.as_ref().map(|access| access.require_signin).unwrap_or(false)
}

pub fn allow_signup() -> bool {
    CONFIG_VALUE.access.as_ref().map(|access| access.allow_signup).unwrap_or(true)
}

// Open even when sign-in is required: the frontend itself (so the sign-in page loads), what you need to sign in (or
// join), the instance settings, and the crawler endpoints, which check crawler keys and crawl tokens themselves.
fn open_path(path: &str) -> bool {
    !path.starts_with("/api/")
        || path.starts_with("/api/native-v1/auth/")
        || path.starts_with("/api/native-v1/crawler/")
        || path == "/api/native-v1/account/me"
        || path == "/api/native-v1/instance"
}

/// Middleware: verifies the request's HTTP Message Signature, if it has one, and leaves the result in the request's
/// extensions for the RequestAuthenticationOutput extractor (main.rs). A signature that doesn't verify is a 401
/// rather than being treated as signed out, so a client with revoked credentials finds out. With require_signin on,
/// everything but the open paths needs a valid signature.
pub async fn authentication(request: Request, next: Next) -> Response {
    // Preflights are left to CORS.
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }

    let mut request = request;
    if request.headers().contains_key("signature-input") {
        let (mut parts, body) = request.into_parts();
        let body = match axum::body::to_bytes(body, MAX_SIGNED_BODY_BYTES).await {
            Ok(body) => body,
            Err(_) => return ApiError(StatusCode::PAYLOAD_TOO_LARGE, error_message("The request body is too large.")).into_response()
        };

        let verified = match crate::DB_POOL.get() {
            Ok(mut db) => crate::globals::auth::verify_request(&mut db, &parts, &body),
            Err(e) => {
                eprintln!("Database pool error: {:?}", e);
                return ApiError::internal("Failed to get a database connection.").into_response();
            }
        };
        match verified {
            Ok(crate::globals::auth::RequestSigner::Device(output)) => { parts.extensions.insert(output); },
            Ok(crate::globals::auth::RequestSigner::Crawler(output)) => { parts.extensions.insert(output); },
            Err(message) => {
                return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({
                    "error": true,
                    "unauthorized": true,
                    "message": format!("Authentication failed: {}", message)
                }))).into_response();
            }
        }
        request = Request::from_parts(parts, Body::from(body));
    }

    let signed_in = request.extensions().get::<crate::structs::RequestAuthenticationOutput>().is_some();
    if !signed_in && require_signin() && !open_path(request.uri().path()) {
        return ApiError::unauthorized().into_response();
    }

    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};
    use axum::Router;
    use tower::ServiceExt;

    // Run with sign-in required: lighthouse_config=$'[access]\nrequire_signin = true' cargo test authentication
    #[tokio::test]
    async fn authentication_blocks_api_but_not_signing_in() {
        if std::env::var("lighthouse_config").is_err() || !require_signin() {
            eprintln!("skipping: run with [access] require_signin = true");
            return;
        }
        let app = Router::new()
            .route("/api/native-v1/query/list", get(|| async { "query" }))
            .route("/api/native-v1/auth/signin", post(|| async { "signin" }))
            .route("/api/native-v1/instance", get(|| async { "instance" }))
            .route("/search", get(|| async { "frontend" }))
            .layer(axum::middleware::from_fn(authentication));
        let status = |method: &str, uri: &str| {
            let app = app.clone();
            let request = Request::builder().method(method).uri(uri).body(Body::empty()).unwrap();
            async move { app.oneshot(request).await.unwrap().status() }
        };
        assert_eq!(status("GET", "/api/native-v1/query/list").await, StatusCode::UNAUTHORIZED);
        assert_eq!(status("POST", "/api/native-v1/auth/signin").await, StatusCode::OK);
        assert_eq!(status("GET", "/api/native-v1/instance").await, StatusCode::OK);
        assert_eq!(status("GET", "/search").await, StatusCode::OK);
    }
}
