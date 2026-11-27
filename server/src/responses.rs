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

// Lets endpoints return Result<(StatusCode, Json<Value>), ApiError> and use `?` instead of `.expect()` (which panics the request).
// Also used as the rejection for the authentication extractor.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub Value);

pub type ApiResult = Result<(StatusCode, Json<Value>), ApiError>;

impl ApiError {
    pub fn bad_request(message: &str) -> Self {
        ApiError(StatusCode::BAD_REQUEST, error_message(message))
    }

    pub fn not_found(message: &str) -> Self {
        ApiError(StatusCode::NOT_FOUND, not_found(message))
    }

    pub fn unauthorized() -> Self {
        ApiError(StatusCode::UNAUTHORIZED, not_authorized())
    }

    pub fn forbidden(message: &str) -> Self {
        ApiError(StatusCode::FORBIDDEN, error_message(message))
    }

    pub fn internal(message: &str) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, error_message(message))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

impl From<diesel::result::Error> for ApiError {
    fn from(error: diesel::result::Error) -> Self {
        eprintln!("Database error: {:?}", error);
        ApiError::internal("Something went wrong querying the database.")
    }
}

impl From<diesel::r2d2::PoolError> for ApiError {
    fn from(error: diesel::r2d2::PoolError) -> Self {
        eprintln!("Database pool error: {:?}", error);
        ApiError::internal("Failed to get a database connection.")
    }
}

impl From<opensearch::Error> for ApiError {
    fn from(error: opensearch::Error) -> Self {
        eprintln!("Search backend error: {:?}", error);
        ApiError::internal("Sorry, something went wrong.")
    }
}

pub fn ok(data: Value) -> ApiResult {
    Ok((StatusCode::OK, Json(data)))
}
