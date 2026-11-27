use serde_json::{Value, json};

pub fn error_message(message: &str) -> Value {
    return json!({
        "error": true,
        "message": message.to_string()
    })
}

pub fn not_found(message: &str) -> Value {
    return json!({
        "error": true,
        "message": message.to_string(),
        "not_found": true
    })
}

pub fn not_authorized() -> Value {
    return json!({
        "error": true,
        "message": "Authentication failed (you must authenticate).",
        "unauthorized": true
    })
}

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

// Lets endpoints return Result<(StatusCode, Json<Value>), Api_error> and use `?` instead of `.expect()` (which panics the request).
// Also used as the rejection for the authentication extractor.
#[derive(Debug)]
pub struct Api_error(pub StatusCode, pub Value);

pub type Api_result = Result<(StatusCode, Json<Value>), Api_error>;

impl Api_error {
    pub fn bad_request(message: &str) -> Self {
        Api_error(StatusCode::BAD_REQUEST, error_message(message))
    }

    pub fn not_found(message: &str) -> Self {
        Api_error(StatusCode::NOT_FOUND, not_found(message))
    }

    pub fn unauthorized() -> Self {
        Api_error(StatusCode::UNAUTHORIZED, not_authorized())
    }

    pub fn forbidden(message: &str) -> Self {
        Api_error(StatusCode::FORBIDDEN, error_message(message))
    }

    pub fn internal(message: &str) -> Self {
        Api_error(StatusCode::INTERNAL_SERVER_ERROR, error_message(message))
    }
}

impl IntoResponse for Api_error {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

impl From<diesel::result::Error> for Api_error {
    fn from(error: diesel::result::Error) -> Self {
        eprintln!("Database error: {:?}", error);
        Api_error::internal("Something went wrong querying the database.")
    }
}

impl From<diesel::r2d2::PoolError> for Api_error {
    fn from(error: diesel::r2d2::PoolError) -> Self {
        eprintln!("Database pool error: {:?}", error);
        Api_error::internal("Failed to get a database connection.")
    }
}

impl From<opensearch::Error> for Api_error {
    fn from(error: opensearch::Error) -> Self {
        eprintln!("Search backend error: {:?}", error);
        Api_error::internal("Sorry, something went wrong.")
    }
}

pub fn ok(data: Value) -> Api_result {
    Ok((StatusCode::OK, Json(data)))
}
