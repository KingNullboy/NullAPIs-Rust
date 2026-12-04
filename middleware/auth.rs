use crate::db;
use axum::{
	extract::{Request, State},
	http::StatusCode,
	middleware::Next,
	response::{IntoResponse, Response},
};
use sqlx::Row;
use std::sync::OnceLock;

pub static SECRET_KEY: OnceLock<String> = OnceLock::new();

pub fn init() -> () {
	SECRET_KEY
		.set(std::env::var("SECRET_KEY").expect("SECRET_KEY doesn't exist"))
		.expect("Secret key already initialized");
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Claims {
	pub username: String,
	pub v: i32,
	pub iat: usize,
	pub exp: usize,
}

fn verifytoken(token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
	let key = jsonwebtoken::DecodingKey::from_secret(
		SECRET_KEY
			.get()
			.expect("Secret key not initialized")
			.as_bytes(),
	);
	jsonwebtoken::decode::<Claims>(token, &key.unwrap(), &jsonwebtoken::Validation::default())
		.map(|decoded: jsonwebtoken::TokenData<Claims>| decoded.claims)
}

pub enum AuthError {
	Invalid,
	Revoked,
	Database(sqlx::Error),
}

pub async fn verifysession(
	pool: &sqlx::PgPool,
	token: &str,
) -> Result<sqlx::postgres::PgRow, AuthError> {
	if token.trim().is_empty() {
		return Err(AuthError::Invalid);
	}

	let decoded = match verifytoken(token) {
		Ok(value) => value,
		Err(_) => return Err(AuthError::Invalid),
	};

	let version = db::get(
		pool,
		sqlx::query("SELECT version FROM users WHERE username = $1").bind(&decoded.username),
	)
	.await
	.map_err(AuthError::Database)?;
	if version.is_empty() {
		return Err(AuthError::Invalid);
	}
	if version[0]
		.try_get::<i32, _>("version")
		.map_err(AuthError::Database)?
		!= decoded.v
	{
		return Err(AuthError::Revoked);
	}

	let user = db::get(
		pool,
		sqlx::query("SELECT username FROM users WHERE username = $1").bind(decoded.username),
	)
	.await
	.map_err(AuthError::Database)?;
	if user.is_empty() {
		return Err(AuthError::Invalid);
	}

	Ok(user.into_iter().next().unwrap())
}

#[derive(serde::Serialize)]
pub struct ApiMsg {
	pub msg: String,
}

pub async fn authenticate(
	State(pool): State<sqlx::PgPool>,
	mut request: Request,
	next: Next,
) -> Response {
	let token = request
		.headers()
		.get(axum::http::header::COOKIE)
		.and_then(|cookies| cookies.to_str().ok())
		.and_then(|cookies| {
			cookie::Cookie::split_parse(cookies)
				.filter_map(Result::ok)
				.find(|cookie| cookie.name() == "token")
				.map(|cookie| cookie.value().to_string())
		});

	if token.is_none() {
		return (
			StatusCode::UNAUTHORIZED,
			axum::Json(ApiMsg {
				msg: "You must provide a token".to_string(),
			}),
		)
			.into_response();
	}

	let user = match verifysession(&pool, &token.unwrap()).await {
		Ok(user) => user,
		Err(AuthError::Invalid) => {
			return (
				StatusCode::UNAUTHORIZED,
				axum::Json(ApiMsg {
					msg: "Invalid something-or-other".to_string(),
				}),
			)
				.into_response();
		}
		Err(AuthError::Revoked) => {
			return (
				StatusCode::FORBIDDEN,
				axum::Json(ApiMsg {
					msg: "Token revoked".to_string(),
				}),
			)
				.into_response();
		}
		Err(AuthError::Database(err)) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				axum::Json(ApiMsg {
					msg: format!("Database error {err}"),
				}),
			)
				.into_response();
		}
	};

	request.extensions_mut().insert(std::sync::Arc::new(user));
	next.run(request).await
}
