use crate::{
	db,
	middleware::auth::{ApiMsg, authenticate},
};
use axum::{
	Extension, Json, Router,
	body::Bytes,
	extract::{DefaultBodyLimit, Path, Query, State},
	http::StatusCode,
	middleware,
	response::IntoResponse,
	routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, Row, postgres::PgRow, types::uuid};
use std::time::UNIX_EPOCH;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
pub struct Post {
	pub id: Uuid,
	pub sub: String,
	pub author_username: String,
	pub pfp: String,
	pub title: String,
	pub content: String,
	pub timestamp: i64,
}

#[derive(Deserialize)]
pub struct PostsReq {
	pub sub: Option<String>,
	pub offset: Option<i64>,
}

pub async fn getposts(
	Extension(_user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Query(body): Query<PostsReq>,
) -> impl IntoResponse {
	Json(json!({ "posts": match db::getas(
		&pool,
		sqlx::query_as::<_, Post>(
			"SELECT * FROM posts WHERE sub = $1 ORDER BY timestamp DESC LIMIT 25 OFFSET $2",
		)
			.bind(
				body.sub
				.unwrap_or("index".to_string())
				.chars()
				.filter(|c| c.is_ascii_alphanumeric())
				.collect::<String>()
				.to_lowercase()
				.chars()
				.take(30)
				.collect::<String>()
			)
			.bind(body.offset.unwrap_or(0).max(0)),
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
	} }))
	.into_response()
}

#[derive(Deserialize)]
pub struct PostReq {
	title: Option<String>,
	content: Option<String>,
	sub: Option<String>,
}

pub async fn sendpost(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Json(body): Json<PostReq>,
) -> impl IntoResponse {
	match db::put(&pool, sqlx::query("INSERT INTO posts (id, sub, author_username, pfp, title, content, timestamp) VALUES ($1, $2, $3, $7, $4, $5, $6)")
		.bind(Uuid::new_v4())
		.bind(body.sub.unwrap_or("index".to_string()).chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase().chars().take(30).collect::<String>())
		.bind(user.get::<String, _>("username"))
		.bind(user.get::<String, _>("pfp"))
		.bind(ammonia::clean(&body.title.unwrap_or("Untitled".to_string()).chars().take(100).collect::<String>()))
		.bind(ammonia::clean(&body.content.unwrap_or("".to_string()).chars().take(500).collect::<String>()))
		.bind(
			match std::time::SystemTime::now()
				.duration_since(UNIX_EPOCH) {
					Ok(value) => value,
					Err(_) => return (
                		StatusCode::INTERNAL_SERVER_ERROR,
                		Json(ApiMsg {
                    		msg: "Failed to get current time".to_string(),
                	}),
            		)
                		.into_response()
				}
				.as_millis() as i64
		)
	)
	.await {
		Ok(_) => return Json(json!({ "status": "success" })).into_response(),
		Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg{msg: "Failed to create post".to_string()})).into_response()
	};
}

pub async fn deletepost(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Path(id): Path<Uuid>,
) -> impl IntoResponse {
	if match match db::get(
		&pool,
		sqlx::query("SELECT author_username FROM posts WHERE id = $1").bind(id),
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
	}
	.first()
	{
		Some(value) => value,
		None => {
			return (
				StatusCode::NOT_FOUND,
				Json(ApiMsg {
					msg: "Post not found".to_string(),
				}),
			)
				.into_response();
		}
	}
	.get::<String, _>("author_username")
		== user.get::<String, _>("username")
		|| user
			.get::<Vec<String>, _>("roles")
			.iter()
			.any(|role| role == "admin")
	{
		match db::put(
			&pool,
			sqlx::query("DELETE FROM posts WHERE id = $1").bind(id),
		)
		.await
		{
			Ok(_) => return Json(json!({ "status": "success" })).into_response(),
			Err(_) => {
				return (
					StatusCode::INTERNAL_SERVER_ERROR,
					Json(ApiMsg {
						msg: "Failed to delete post".to_string(),
					}),
				)
					.into_response();
			}
		}
	}
	return (
		StatusCode::FORBIDDEN,
		Json(ApiMsg {
			msg: "You are neither an admin nor the author of this post".to_string(),
		}),
	)
		.into_response();
}

#[derive(Deserialize)]
pub struct SearchReq {
	#[serde(rename = "type")]
	pub kind: Option<String>,
	pub q: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SearchPost {
	pub id: Uuid,
	pub title: String,
	pub sub: String,
	pub author_username: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SearchSub {
	slug: String,
	display_name: String,
}

pub async fn search(
	Extension(_user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Query(body): Query<SearchReq>,
) -> impl IntoResponse {
	let q: String = match body
		.q
		.as_deref()
		.unwrap_or("")
		.trim()
		.chars()
		.take(50)
		.filter(|&c| c != '%' && c != '_' && c != '\\')
		.collect::<String>()
		.as_str()
	{
		"" => "index",
		value => value,
	}
	.to_string();

	if q.chars().count() < 2 {
		return Json(json!([])).into_response();
	}

	if body.kind == Some("sub".to_string()) {
		return Json(
			match db::getas(
				&pool,
				sqlx::query_as::<_, SearchSub>(
					"SELECT slug, display_name FROM subs WHERE display_name ILIKE $1 OR slug ILIKE $1 LIMIT 10",
				)
				.bind(format!("%{q}%")),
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
			},
		)
		.into_response();
	}

	Json(match db::getas(&pool, sqlx::query_as::<_, SearchPost>(match body.kind.as_deref() {
		Some("title") => "SELECT id, title, sub, author_username FROM posts WHERE title ILIKE $1 ORDER BY timestamp DESC LIMIT 20",
		Some("content") => "SELECT id, title, sub, author_username FROM posts WHERE content ILIKE $1 ORDER BY timestamp DESC LIMIT 20",
		Some("user") => "SELECT id, title, sub, author_username FROM posts WHERE author_username ILIKE $1 ORDER BY timestamp DESC LIMIT 20",
		_ => "SELECT id, title, sub, author_username FROM posts WHERE title ILIKE $1 OR content ILIKE $1 ORDER BY timestamp DESC LIMIT 20"
	}).bind(format!("%{q}%"))).await {
		Ok(value) => value,
		Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg{msg: "Something databasey failed".to_string()})).into_response()
	}).into_response()
}

pub async fn upload(
	Extension(user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	body: Bytes,
) -> impl IntoResponse {
	let kind: Option<infer::Type> = infer::get(&body);

	let Some(kind) = kind else {
		return (
			StatusCode::BAD_REQUEST,
			Json(ApiMsg {
				msg: "Invalid image".to_string(),
			}),
		)
			.into_response();
	};

	if !["image/jpeg", "image/png", "image/jp2", "image/jxl"].contains(&kind.mime_type()) {
		return (
			StatusCode::BAD_REQUEST,
			Json(ApiMsg {
				msg: "Invalid image format: must be JPEG, PNG, JPEG 2000, JPEG XL".to_string(),
			}),
		)
			.into_response();
	}

	let id: Uuid = Uuid::new_v4();

	let img: Option<image::RgbaImage>;

	if kind.mime_type() != "image/jp2" && kind.mime_type() != "image/jxl" {
		let wh: (u32, u32) = match match image::ImageReader::new(std::io::Cursor::new(&body))
			.with_guessed_format()
		{
			Ok(value) => value,
			Err(_) => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Failed to read image dimensions".to_string(),
					}),
				)
					.into_response();
			}
		}
		.into_dimensions()
		{
			Ok(value) => value,
			Err(_) => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Failed to read image dimensions".to_string(),
					}),
				)
					.into_response();
			}
		};
		if wh.0 as u64 * wh.1 as u64 > 1920 * 1080 {
			return (
				StatusCode::PAYLOAD_TOO_LARGE,
				Json(ApiMsg {
					msg: "Image exceeds the maximum resolution of 2,073,600 pixels".to_string(),
				}),
			)
				.into_response();
		}

		img = Some(match image::load_from_memory(&body) {
			Ok(value) => value.into_rgba8(),
			Err(_) => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Failed to load image".to_string(),
					}),
				)
					.into_response();
			}
		});
	} else if kind.mime_type() == "image/jp2" {
		let jp2 =
			match hayro_jpeg2000::Image::new(&body, &hayro_jpeg2000::DecodeSettings::default()) {
				Ok(value) => value,
				Err(_) => {
					return (
						StatusCode::BAD_REQUEST,
						Json(ApiMsg {
							msg: "Failed to decode image".to_string(),
						}),
					)
						.into_response();
				}
			};

		if jp2.width() as u64 * jp2.height() as u64 > 1920 * 1080 {
			return (
				StatusCode::PAYLOAD_TOO_LARGE,
				Json(ApiMsg {
					msg: "Image exceeds the maximum resolution of 2,073,600 pixels".to_string(),
				}),
			)
				.into_response();
		}
		let mut raw: Vec<u8> = match jp2.decode(&mut hayro_jpeg2000::DecoderContext::default()) {
			Ok(value) => value.data_u8(),
			Err(_) => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Failed to decode image".to_string(),
					}),
				)
					.into_response();
			}
		};

		raw = match jp2.color_space() {
			hayro_jpeg2000::ColorSpace::Gray => raw
				.chunks_exact(if !jp2.has_alpha() { 1 } else { 2 })
				.flat_map(|p| [p[0], p[0], p[0], if !jp2.has_alpha() { 255 } else { p[1] }])
				.collect::<Vec<u8>>(),
			hayro_jpeg2000::ColorSpace::RGB => raw
				.chunks_exact(if !jp2.has_alpha() { 3 } else { 4 })
				.flat_map(|p| [p[0], p[1], p[2], if !jp2.has_alpha() { 255 } else { p[3] }])
				.collect::<Vec<u8>>(),
			_ => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Image is not in a supported colorspace".to_string(),
					}),
				)
					.into_response();
			}
		};

		img = Some(
			match image::RgbaImage::from_raw(jp2.width(), jp2.height(), raw) {
				Some(value) => value,
				None => {
					return (
						StatusCode::BAD_REQUEST,
						Json(ApiMsg {
							msg: "Failed to decode image".to_string(),
						}),
					)
						.into_response();
				}
			},
		);
	} else {
		let jxl = match jxl_oxide::JxlImage::builder().read(std::io::Cursor::new(&body)) {
			Ok(value) => value,
			Err(_) => {
				return (
					StatusCode::BAD_REQUEST,
					Json(ApiMsg {
						msg: "Failed to decode image".to_string(),
					}),
				)
					.into_response();
			}
		};

		if jxl.num_loaded_frames() > 1 {
			return (
				StatusCode::BAD_REQUEST,
				Json(ApiMsg {
					msg: "Images multiple frames are not allowed".to_string(),
				}),
			)
				.into_response();
		}

		if jxl.width() as u64 * jxl.height() as u64 > 1920 * 1080 {
			return (
				StatusCode::PAYLOAD_TOO_LARGE,
				Json(ApiMsg {
					msg: "Image exceeds the maximum resolution of 2,073,600 pixels".to_string(),
				}),
			)
				.into_response();
		}

		img = None;
	}

	let mut encoded: Vec<u8> = Vec::new();

	if kind.mime_type() == "image/jxl" {
		encoded = body.to_vec();
	} else {
		let Some(img) = img else {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Image processing failed".to_string(),
				}),
			)
				.into_response();
		};
		match zune_jpegxl::JxlSimpleEncoder::new(
			img.as_raw(),
			zune_core::options::EncoderOptions::new(
				img.width() as usize,
				img.height() as usize,
				zune_core::colorspace::ColorSpace::RGBA,
				zune_core::bit_depth::BitDepth::Eight,
			),
		)
		.encode(&mut encoded)
		{
			Ok(_) => {}
			Err(_) => {
				return (
					StatusCode::INTERNAL_SERVER_ERROR,
					Json(ApiMsg {
						msg: "Failed to encode image".to_string(),
					}),
				)
					.into_response();
			}
		};
	}

	match db::put(
		&pool,
		sqlx::query(
			"INSERT INTO images (id, author_username, format, data) VALUES ($1, $2, $3, $4)",
		)
		.bind(id)
		.bind(user.get::<String, _>("username"))
		.bind(kind.mime_type())
		.bind(encoded),
	)
	.await
	{
		Ok(_) => Json(json!({ "id": id })).into_response(),
		Err(_) => (
			StatusCode::INTERNAL_SERVER_ERROR,
			Json(ApiMsg {
				msg: "Something databasey failed".to_string(),
			}),
		)
			.into_response(),
	}
}

pub async fn getimage(
	Extension(_user): Extension<std::sync::Arc<PgRow>>,
	State(pool): State<PgPool>,
	Path(id): Path<Uuid>,
) -> impl IntoResponse {
	let data: Vec<u8> = match match match db::get(
		&pool,
		sqlx::query("SELECT data FROM images WHERE id = $1").bind(id),
	)
	.await
	{
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::NOT_FOUND,
				Json(ApiMsg {
					msg: "Could not find an image with that ID".to_string(),
				}),
			)
				.into_response();
		}
	}
	.first()
	{
		Some(value) => value,
		None => {
			return (
				StatusCode::NOT_FOUND,
				Json(ApiMsg {
					msg: "Could not find an image with that ID".to_string(),
				}),
			)
				.into_response();
		}
	}
	.try_get("data")
	{
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Failed to retrieve image data".to_string(),
				}),
			)
				.into_response();
		}
	};
	([(axum::http::header::CONTENT_TYPE, "image/jxl")], data).into_response()
}

pub fn nullmedia(pool: &PgPool) -> Router {
	Router::new()
		.route("/posts", get(getposts))
		.route("/post", post(sendpost))
		.route("/delete/{id}", delete(deletepost))
		.route("/search", get(search))
		.route(
			"/upload",
			post(upload).layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
		)
		.route("/getimage/{id}", get(getimage))
		.layer(middleware::from_fn_with_state(pool.clone(), authenticate))
		.with_state(pool.clone())
}
