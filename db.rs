use sqlx::{
	IntoArguments, PgPool, Postgres,
	postgres::{PgConnectOptions, PgPoolOptions, PgQueryResult, PgRow},
	query::{Query, QueryAs, QueryScalar},
};

pub async fn connect() -> Result<PgPool, sqlx::Error> {
	PgPoolOptions::new()
		.max_connections(10)
		.connect_with(
			PgConnectOptions::new()
				.host("127.0.0.1")
				.port(5432)
				.username("kingnullboy")
				.database("nullapis"),
		)
		.await
}

pub async fn get<'q, A>(
	pool: &PgPool,
	what: Query<'q, Postgres, A>,
) -> Result<Vec<PgRow>, sqlx::Error>
where
	A: IntoArguments<Postgres>,
{
	what.fetch_all(pool).await
}

pub async fn getas<'q, O, A>(
	pool: &PgPool,
	what: QueryAs<'q, Postgres, O, A>,
) -> Result<Vec<O>, sqlx::Error>
where
	O: for<'r> sqlx::FromRow<'r, PgRow> + Send + Unpin,
	A: IntoArguments<Postgres>,
{
	what.fetch_all(pool).await
}

pub async fn getsc<'q, O, A>(
	pool: &PgPool,
	what: QueryScalar<'q, Postgres, O, A>,
) -> Result<Vec<O>, sqlx::Error>
where
	O: for<'r> sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres> + Send + Unpin,
	A: IntoArguments<Postgres>,
{
	what.fetch_all(pool).await
}

pub async fn put<'q, A>(
	pool: &PgPool,
	what: Query<'q, Postgres, A>,
) -> Result<PgQueryResult, sqlx::Error>
where
	A: IntoArguments<Postgres>,
{
	what.execute(pool).await
}
