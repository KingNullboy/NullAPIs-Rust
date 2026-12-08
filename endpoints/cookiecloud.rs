use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
	db,
	middleware::auth::{ApiMsg, authenticate},
};
use axum::{
	Extension, Json, Router,
	extract::{DefaultBodyLimit, State},
	http::StatusCode,
	middleware,
	response::IntoResponse,
	routing::{get, put},
};
use serde_json::json;
use sha2::Digest;
use sqlx::{PgPool, Row, postgres::PgRow};

pub async fn getuser(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(_pool): State<PgPool>,
) -> impl IntoResponse {
	Json(json!({ "username": user.get::<String, _>("username"), "nickname": user.get::<String, _>("nickname"), "pfp": user.get::<String, _>("pfp") }))
		.into_response()
}

pub async fn getstatus(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
) -> impl IntoResponse {
	let rows: Vec<PgRow> = match db::get(
		&pool,
		sqlx::query(
			"SELECT revision, save_hash, updated_at FROM cookie_clicker_saves WHERE username = $1",
		)
		.bind(user.get::<String, _>("username")),
	)
	.await
	{
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Something databasey failed".to_string(),
				}),
			)
				.into_response();
		}
	};

	let result = match rows.first() {
		Some(value) => value,
		None => {
			return Json(json!({
				"exists": false,
				"revision": 0,
				"hash": null,
				"updatedAt": null
			}))
			.into_response();
		}
	};

	Json(json!({
		"exists": true,
		"revision": result.get::<Option<i32>, _>("revision").unwrap_or(0),
		"hash": result.get::<Option<String>, _>("save_hash"),
		"updatedAt": result.get::<Option<i64>, _>("updated_at"),
	}))
	.into_response()
}

pub async fn getsave(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
) -> impl IntoResponse {
	let save: Vec<PgRow> = match db::get(&pool, sqlx::query("SELECT save_data, save_hash, revision, updated_at FROM cookie_clicker_saves WHERE username = $1").bind(user.get::<String, _>("username"))).await {
		Ok(value) => value,
		Err(_) => return (
			StatusCode::INTERNAL_SERVER_ERROR,
			Json(ApiMsg {
				msg: "Something databasey failed".to_string(),
			}),
		)
			.into_response()
	};
	let save: &PgRow = match save.first() {
		Some(value) => value,
		None => {
			return (
				StatusCode::NOT_FOUND,
				Json(json!({"error": "Save file does not exist", "revision": 0})),
			)
				.into_response();
		}
	};
	let save_data: String = match String::from_utf8(
		match zstd::bulk::decompress(&save.get::<Vec<u8>, _>("save_data"), 128 * 1024) {
			Ok(value) => value,
			Err(_) => {
				return (
					StatusCode::INTERNAL_SERVER_ERROR,
					Json(ApiMsg {
						msg: "Failed to decompress save".into(),
					}),
				)
					.into_response();
			}
		},
	) {
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Invalid UTF-8 in save".into(),
				}),
			)
				.into_response();
		}
	};

	Json(json!({
		"save_data": save_data,
		"hash": save.get::<String, _>("save_hash"),
		"revision": save.get::<i32, _>("revision"),
		"updatedAt": save.get::<i64, _>("updated_at")
	}))
	.into_response()
}

#[derive(serde::Deserialize)]
pub struct PutSaveBody {
	#[serde(rename = "saveData")]
	pub save_data: String,
	#[serde(rename = "expectedRevision")]
	pub expected_revision: i32,
}

pub async fn putsave(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Json(body): Json<PutSaveBody>,
) -> impl IntoResponse {
	if body.save_data.is_empty() {
		return (
			StatusCode::BAD_REQUEST,
			Json(json!(ApiMsg {
				msg: "save_data must not be empty".to_string()
			})),
		)
			.into_response();
	}

	match match db::get(
		&pool,
		sqlx::query("WITH updated AS ( UPDATE cookie_clicker_saves SET save_data = $2, save_hash = $3, revision = revision +1, updated_at = $5 WHERE username = $1 AND revision = $4 RETURNING revision, updated_at ), inserted AS ( INSERT INTO cookie_clicker_saves (username, save_data, save_hash, revision, updated_at) SELECT $1, $2, $3, 1, $5 WHERE $4 = 0 AND NOT EXISTS ( SELECT 1 FROM cookie_clicker_saves WHERE username = $1 ) ON CONFLICT (username) DO NOTHING RETURNING revision, updated_at ) SELECT * FROM updated UNION ALL SELECT * FROM inserted")
			.bind(user.get::<String, _>("username"))
			.bind(match zstd::bulk::compress(
				body.save_data.as_bytes(), 3) {
					Ok(value) => value,
					Err(_) => return (
						StatusCode::INTERNAL_SERVER_ERROR,
						Json(ApiMsg{msg: "Failed to compress save".to_string()})
					)
						.into_response()
				}
			)
				.bind(
					sha2::Sha256::digest(
						body.save_data.as_bytes()
					)
						.iter()
						.map(|b| format!("{b:02x}"))
						.collect::<String>()
			)
			.bind(body.expected_revision)
			.bind(
				match SystemTime::now()
					.duration_since(UNIX_EPOCH) {
						Ok(value) => value,
						Err(_) => return (
							StatusCode::INTERNAL_SERVER_ERROR,
							Json(ApiMsg {msg: "Failed to get current time".to_string()})
						)
							.into_response()
				}
					.as_millis() as i64
			)
		).await {
			Ok(value) => value,
			Err(_) => return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg{msg: "Something databasey failed".to_string()})
			)
				.into_response()
	}.first() {
		Some(value) => value,
		None => {
			let rev = match match db::get(&pool, sqlx::query("SELECT revision FROM cookie_clicker_saves WHERE username = $1").bind(user.get::<String, _>("username"))).await {
				Ok(value) => value,
				Err(_) => return (
					StatusCode::INTERNAL_SERVER_ERROR,
					Json(ApiMsg{msg: "Something databasey failed".to_string()})
				)
					.into_response()
			}.first() {
				Some(value) => value.get::<i32, _>("revision"),
				None => 0
			};
			return (StatusCode::CONFLICT, Json(json!({ "currentRevision": rev }))).into_response();
		}
	};
	Json(json!({ "status": "success" })).into_response()
}

pub fn cookiecloud(pool: &PgPool) -> Router {
	Router::new()
		.route("/me", get(getuser))
		.route("/status", get(getstatus))
		.route("/save", get(getsave))
		.route(
			"/save",
			put(putsave).layer(DefaultBodyLimit::max(128 * 1024)),
		)
		.layer(middleware::from_fn_with_state(pool.clone(), authenticate))
		.with_state(pool.clone())
}
