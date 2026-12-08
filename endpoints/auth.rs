use crate::db;
use crate::middleware::auth::{ApiMsg, Claims, SECRET_KEY};
use axum::{
	Json, Router,
	extract::State,
	http::{StatusCode, header::SET_COOKIE},
	response::IntoResponse,
	routing::post,
};
use axum_ratelimit::{IdentityError, RateLimitConfig, RateLimitLayer, store::MemoryStore};
use sqlx::{Row, postgres::PgPool};
use std::{
	net::IpAddr,
	time::{SystemTime, UNIX_EPOCH},
};

#[derive(serde::Deserialize)]
pub struct LoginReq {
	username: String,
	password: String,
}

pub async fn login(State(pool): State<PgPool>, Json(body): Json<LoginReq>) -> impl IntoResponse {
	let passnver = match db::get(
		&pool,
		sqlx::query("SELECT * FROM users WHERE username = $1").bind(&body.username),
	)
	.await
	{
		Ok(value) => match value.first() {
			Some(user) => (
				match user.try_get::<String, _>("password") {
					Ok(value) => value,
					Err(_) => {
						return (
							StatusCode::INTERNAL_SERVER_ERROR,
							Json(ApiMsg {
								msg: "Something databasey broke".to_string(),
							}),
						)
							.into_response();
					}
				},
				match user.try_get::<i32, _>("version") {
					Ok(value) => value,
					Err(_) => {
						return (
							StatusCode::INTERNAL_SERVER_ERROR,
							Json(ApiMsg {
								msg: "Something databasey broke".to_string(),
							}),
						)
							.into_response();
					}
				},
			),
			None => return StatusCode::UNAUTHORIZED.into_response(),
		},
		Err(_) => {
			return StatusCode::INTERNAL_SERVER_ERROR.into_response();
		}
	};

	let ver = passnver.1;
	let passwordmatches = match match tokio::task::spawn_blocking(move || {
		bcrypt::verify(&body.password, &passnver.0)
	})
	.await
	{
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Password verification task failed".to_string(),
				}),
			)
				.into_response();
		}
	} {
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Password verification failed".to_string(),
				}),
			)
				.into_response();
		}
	};
	println!(
		"Attempted login by {}, password {}",
		body.username,
		if passwordmatches {
			"matches"
		} else {
			"does not match"
		}
	);

	let now = SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap()
		.as_secs() as usize;
	if passwordmatches {
		let token = jsonwebtoken::encode(
			&jsonwebtoken::Header::default(),
			&Claims {
				username: body.username.to_string(),
				v: ver,
				iat: now,
				exp: now + 60 * 60 * 24 * 7,
			},
			&jsonwebtoken::EncodingKey::from_secret(
				SECRET_KEY
					.get()
					.expect("Secret key not initialized")
					.as_bytes(),
			)
			.unwrap(),
		)
		.unwrap();

		println!("Successful login by {}", body.username);

		return (
			StatusCode::OK,
			[(
				SET_COOKIE,
				cookie::Cookie::build(("token", token))
					.http_only(true)
					.same_site(cookie::SameSite::Strict)
					.secure(true)
					.max_age(cookie::time::Duration::days(7))
					.path("/")
					.build()
					.to_string(),
			)],
			Json(serde_json::json!({
				"username": body.username
			})),
		)
			.into_response();
	}

	println!("Login attempt failed for {}", body.username);
	(
		StatusCode::UNAUTHORIZED,
		Json(ApiMsg {
			msg: "Login failed".to_string(),
		}),
	)
		.into_response()
}

pub async fn logout() -> impl IntoResponse {
	(
		StatusCode::OK,
		[(
			SET_COOKIE,
			cookie::Cookie::build(("token", ""))
				.path("/")
				.http_only(true)
				.max_age(cookie::time::Duration::ZERO)
				.secure(true)
				.same_site(cookie::SameSite::Strict)
				.build()
				.to_string(),
		)],
		Json(serde_json::json!({
			"status": "ok"
		})),
	)
}

/*pub async fn create(State(pool): State<PgPool>, Json(body): Json<LoginReq>) -> impl IntoResponse {
	if body.username.len() > 32 || body.username.len() < 3 {
		return (StatusCode::BAD_REQUEST, Json(ApiMsg{msg: "Username must be between 3 and 32 bytes (inclusive)"})).into_response();
	}

	if body.password.len() > 64 || body.password.len() < 12 {
		return (StatusCode::BAD_REQUEST, Json(ApiMsg{msg: "Password must be between 12 and 64 bytes (inclusive)"})).into_response();
	}

	match db::put(&pool, sqlx::query("INSERT INTO users (username, password, version, roles) VALUES ($1, $2, 0, ARRAY['everyone'"])").bind(body.username).bind(match match tokio::task::spawn_blocking(move || bcrypt::hash(body.password, bcrypt::DEFAULT_COST)).await {
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Password hashing task failed",
				}),
			)
				.into_response();
		}
	}
	{
		Ok(value) => value,
		Err(_) => {
			return (
				StatusCode::INTERNAL_SERVER_ERROR,
				Json(ApiMsg {
					msg: "Password hashing failed",
				}),
			)
				.into_response();
		}
	})).await {
		Ok(value) => value,
		Err(sqlx::Error::Database(err)) if err.code().as_deref() == Some("23505") => return (StatusCode::CONFLICT, Json(ApiMsg{msg: "Username already exists"})).into_response(),
		Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg{msg: "Failed to create user due to something databasey"})).into_response()
	};

	return (StatusCode::CREATED, Json(ApiMsg{msg: "User created, hoorah"})).into_response()
}*/

pub fn auth(pool: &PgPool) -> Router {
	Router::new()
		.route(
			"/login",
			post(login).layer(
				RateLimitLayer::new(
					RateLimitConfig::default().max_requests(10).window_secs(900),
					MemoryStore::new(),
				)
				.try_id(|parts| {
					parts
						.headers
						.get("x-real-ip")
						.and_then(|v| v.to_str().ok())
						.and_then(|v| v.parse::<IpAddr>().ok())
						.map(|ip| ip.to_string())
						.ok_or(IdentityError::MissingIdentity)
				}),
			),
		)
		.route("/logout", post(logout))
		//.route("/create", post(create))
		.with_state(pool.clone())
}
