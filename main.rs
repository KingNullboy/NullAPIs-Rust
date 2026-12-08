use nullapis_dblib::db;
mod endpoints;
mod middleware;
use axum::Router;

#[tokio::main]
async fn main() {
	middleware::auth::init();

	let pool = db::connect()
		.await
		.expect("Failed to connect to PostgreSQL");

	let app = Router::new()
		.nest("/auth", endpoints::auth::auth(&pool))
		.nest("/nullmedia", endpoints::nullmedia::nullmedia(&pool))
		.nest("/cookiecloud", endpoints::cookiecloud::cookiecloud(&pool));

	let listener = tokio::net::TcpListener::bind("0.0.0.0:3001").await.unwrap();

	axum::serve(listener, app).await.unwrap()
}
