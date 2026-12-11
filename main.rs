use nullapis_dblib::db;
mod endpoints;
mod middleware;
use axum::Router;
use tower_http::cors::{AllowOrigin, CorsLayer};

#[tokio::main]
async fn main() {
	middleware::auth::init();

	let pool = db::connect()
		.await
		.expect("Failed to connect to PostgreSQL");

	let app = Router::new()
		.nest("/auth", endpoints::auth::auth(&pool))
		.nest("/nullmedia", endpoints::nullmedia::nullmedia(&pool))
		.nest("/cookiecloud", endpoints::cookiecloud::cookiecloud(&pool))
		.layer(
			CorsLayer::new()
				.allow_origin(AllowOrigin::predicate(|_, _| true))
				.allow_headers([axum::http::header::CONTENT_TYPE])
				.allow_credentials(true)
				.allow_methods([
					axum::http::Method::GET,
					axum::http::Method::POST,
					axum::http::Method::PUT,
					axum::http::Method::PATCH,
					axum::http::Method::DELETE,
					axum::http::Method::OPTIONS,
				]),
		);

	let listener = tokio::net::TcpListener::bind("0.0.0.0:3001").await.unwrap();

	axum::serve(listener, app).await.unwrap()
}
