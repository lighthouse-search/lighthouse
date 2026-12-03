use std::any::Any;
use std::env;
use std::path::PathBuf;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::Json;

use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::{AllowHeaders, AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_status::SetStatus;

use crate::endpoints::native_api::{account, admin, auth, crawler, query};
use crate::responses::*;

pub fn router() -> Router {
    Router::new()
        .route("/opensearch.xml", get(crate::endpoints::opensearch::opensearch))
        .route("/api/native-v1/auth/signup", post(auth::auth_signup))
        .route("/api/native-v1/auth/signin", post(auth::auth_signin))
        .route("/api/native-v1/auth/signout", post(auth::auth_signout))
        .route("/api/native-v1/auth/password/update", post(auth::auth_password_update))
        .route("/api/native-v1/auth/password/reset/request", post(auth::auth_password_reset_request))
        .route("/api/native-v1/auth/password/reset", post(auth::auth_password_reset))
        .route("/api/native-v1/account/me", get(account::account_me))
        .route("/api/native-v1/account/list", get(account::account_list))
        .route("/api/native-v1/query/list", get(query::query_list))
        .route("/api/native-v1/query/profile", get(query::query_profile))
        .route("/api/native-v1/query/profile/image", get(query::query_profile_image))
        .route("/api/native-v1/crawler/index", post(crawler::crawler_index))
        .route("/api/native-v1/crawler/queue", get(crawler::crawler_queue))
        .route("/api/native-v1/admin/index/job/list", get(admin::admin_index_list))
        .route("/api/native-v1/admin/index/job/update", post(admin::admin_index_update))
        .route("/api/native-v1/instance", get(instance))
        .route("/api/{*path}", any(|| async { (StatusCode::NOT_FOUND, Json(not_found("Not found."))) }))
        // There's no home page of its own; search is the home page.
        .route("/", get(|| async { Redirect::temporary("/search/") }))
        // Anything else is the frontend: Next.js's static export (frontend/_static).
        .fallback_service(frontend())
        // Verifies the request's HTTP Message Signature (if any) and applies [access] require_signin (globals/access.rs).
        // Inside CORS, so preflights are answered without a signature.
        .layer(axum::middleware::from_fn(crate::globals::access::authentication))
        .layer(CatchPanicLayer::custom(panic_response))
        .layer(cors())
}

// TODO: Allow-listing needs to be added here (carried over from the Rocket CORS fairing, which also mirrored any origin).
fn cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::mirror_request())
        .allow_methods([Method::POST, Method::PATCH, Method::PUT, Method::DELETE, Method::HEAD, Method::OPTIONS, Method::GET])
        .allow_headers(AllowHeaders::mirror_request())
        .allow_credentials(true)
}

// Where the frontend's static export is: LIGHTHOUSE_FRONTEND_DIR, otherwise frontend/_static in this checkout for
// debug builds (cargo run), or a frontend/ folder beside the binary for release builds.
fn frontend_dir() -> PathBuf {
    if let Ok(dir) = env::var("LIGHTHOUSE_FRONTEND_DIR") {
        return PathBuf::from(dir);
    }
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../frontend/_static");
    }
    let mut dir = env::current_exe().expect("Failed to get the executable's path");
    dir.pop();
    dir.join("frontend")
}

// The export uses trailingSlash, so every page is <route>/index.html: ServeDir serves those for /<route>/, and
// redirects /<route> there. Unknown paths get the export's 404 page (with a 404 status).
fn frontend() -> ServeDir<SetStatus<ServeFile>> {
    let dir = frontend_dir();
    if !dir.join("404.html").exists() {
        log::warn!("No frontend build at {} (run `npm run build` in frontend/, or set LIGHTHOUSE_FRONTEND_DIR)", dir.display());
    }
    ServeDir::new(&dir).not_found_service(ServeFile::new(dir.join("404.html")))
}

// Handlers still use .expect() in places; this keeps a panic as a JSON 500 (like Rocket's 500 catcher) instead of a dropped connection.
fn panic_response(_error: Box<dyn Any + Send + 'static>) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(error_message("Internal server error"))).into_response()
}

// The instance's access settings, for the frontend: whether to send signed-out visitors to sign in, and whether to offer signup.
async fn instance() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "require_signin": crate::globals::access::require_signin(),
        "allow_signup": crate::globals::access::allow_signup()
    }))
}
