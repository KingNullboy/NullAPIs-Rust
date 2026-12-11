use EasyRust::*;
use nullapis_dblib::db;
use std::io::Write;

#[tokio::main]
async fn main() {
	let pool: sqlx::Pool<sqlx::Postgres> = db::connect()
		.await
		.expect("Failed to connect to PostgreSQL");
	loop {
		for (i, a) in [
			"Create User",
			"Reset Password",
			"Reset User Logins",
			"Ban User",
			"Unban User",
			"Delete User",
			"List Users",
			"List Fortunes",
			"Add Fortune",
			"Delete Fortune",
			"Exit",
		]
		.iter()
		.enumerate()
		{
			println!("{}. {a}", i + 1);
		}
		let act: i64 = match inputi("What do you want to do?\n> ") {
			Ok(value) => value,
			Err(err) => {
				println!("Failed to get input:\n{err}");
				continue;
			}
		};

		match act {
			1 => {
				let uname: String = match inputs("What is the new user's username?\n> ") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};
				let pword: String = match inputs("What is the new user's password?\n> ") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};
				let pfp: String =
					match inputs("What is the new user's pfp (url or pfps/default.png)?\n> ") {
						Ok(value) => value,
						Err(err) => {
							println!("Failed to get input:\n{err}");
							continue;
						}
					};

				if uname.len() > 32 || uname.len() < 3 {
					println!("Username must be between 3 and 32 bytes (inclusive)");
					continue;
				}
				if pword.len() > 64 || pword.len() < 12 {
					println!("Password must be between 12 and 64 bytes (inclusive)");
					continue;
				}

				match db::put(
					&pool,
					sqlx::query("INSERT INTO users (username, password, version, roles, pfp) VALUES ($1, $2, 0, ARRAY['everyone'], $3)")
						.bind(uname)
						.bind(
							match match tokio::task::spawn_blocking(move || {
								bcrypt::hash(pword, bcrypt::DEFAULT_COST)
							})
							.await
							{
								Ok(value) => value,
								Err(err) => {
									println!("Tokio failed the task:\n{err}");
									continue;
								}
							} {
								Ok(value) => value,
								Err(_) => {
									println!("Failed to hash password");
									continue;
								}
							},
						)
						.bind(pfp),
				)
				.await
				{
					Ok(value) => value,
					Err(err) => {
						println!("Failed to create account:\n{err}");
						continue;
					}
				};
			}
			2 => {
				let uname: String = match inputs(
					"What is the username of the user whose password you want to reset?\n> ",
				) {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				let pword: String = match inputs("What is the new password?\n> ") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				if pword.len() > 64 || pword.len() < 12 {
					println!("Password must be between 12 and 64 bytes (inclusive)");
					continue;
				}
				match db::put(
					&pool,
					sqlx::query(
						"UPDATE users SET password = $2, version = version +1 WHERE username = $1",
					)
					.bind(&uname)
					.bind(
						match match tokio::task::spawn_blocking(move || {
							bcrypt::hash(pword, bcrypt::DEFAULT_COST)
						})
						.await
						{
							Ok(value) => value,
							Err(err) => {
								println!("Tokio failed to task: {err}");
								continue;
							}
						} {
							Ok(value) => value,
							Err(err) => {
								println!("Password hashing failed: {err}");
								continue;
							}
						},
					),
				)
				.await
				{
					Ok(_) => println!("Successfully changed {uname}'s password"),
					Err(err) => {
						println!("Failed to change password: {err}");
						continue;
					}
				};
			}
			3 => {
				let input: String = match inputs(
					"What is the username of the user whose logins you want to reset?\n> ",
				) {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				match db::put(
					&pool,
					sqlx::query("UPDATE users SET version = version + 1 WHERE username = $1")
						.bind(&input),
				)
				.await
				{
					Ok(_) => println!("Reset {input}'s logins if they existed"),
					Err(err) => println!("Failed to reset user's logins:\n{err}"),
				};
			}
			4 => {
				let input: String =
					match inputs("What is the username of the user you want to ban?\n> ") {
						Ok(value) => value,
						Err(err) => {
							println!("Failed to get input:\n{err}");
							continue;
						}
					};

				match db::put(
					&pool,
					sqlx::query(
						"UPDATE users SET ban = true, version = version + 1 WHERE username = $1",
					)
					.bind(&input),
				)
				.await
				{
					Ok(_) => println!("Banned {input} if they existed"),
					Err(err) => println!("Failed to ban user:\n{err}"),
				};
			}
			5 => {
				let input: String =
					match inputs("What is the username of the user you want to unban?\n> ") {
						Ok(value) => value,
						Err(err) => {
							println!("Failed to get input:\n{err}");
							continue;
						}
					};

				match db::put(
					&pool,
					sqlx::query("UPDATE users SET ban = false WHERE username = $1").bind(&input),
				)
				.await
				{
					Ok(_) => println!("Unbanned {input} if they existed"),
					Err(err) => println!("Failed to unban user:\n{err}"),
				}
			}
			6 => {
				let input: String = match inputs(
					"What is the username of the user which you wish to delete?\n> ",
				) {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				let confirm: bool = match inputs(
					format!("Are you sure you wish to delete user {input}?\n> ").as_str(),
				) {
					Ok(value) => value.to_lowercase().starts_with("y"),
					Err(_) => false,
				};

				if !confirm {
					continue;
				}

				match db::put(&pool, sqlx::query("WITH del_posts AS ( DELETE FROM posts WHERE author_username = $1 ), del_saves AS ( DELETE FROM cookie_clicker_saves WHERE username = $1 ) DELETE FROM users WHERE username = $1").bind(&input)).await {
					Ok(_) => println!("Deleted {input} if they existed"),
					Err(err) => println!("Failed to delete user and their posts:\n{err}")
				};
			}
			7 => {
				let res: Option<String> = Some(
					match db::getsc(
						&pool,
						sqlx::query_scalar::<_, String>("SELECT username FROM users"),
					)
					.await
					{
						Ok(value) => value,
						Err(err) => {
							println!("An error occured:\n{}", err.to_string().as_str());
							continue;
						}
					}
					.join("\n"),
				);
				println!(
					"Users:\n{}",
					match res {
						Some(value) => value,
						None => "Failed to get users".to_string(),
					}
				);
			}
			8 => {
				let file: &std::path::Path = std::path::Path::new("nullweb.fortune");
				if !file.try_exists().unwrap_or(false) {
					match std::fs::write(
						file,
						"KingNullboy screwed something up, and now this is the only fortune forever.",
					) {
						Ok(value) => value,
						Err(err) => {
							println!("Failed to create fallback fortune file:\n{err}");
							continue;
						}
					};
				}
				for (i, f) in match std::fs::read_to_string(file) {
					Ok(value) => value,
					Err(err) => format!("Failed to read fortune:\n{err}"),
				}
				.split("\n%\n")
				.map(|e| e.trim())
				.enumerate()
				{
					println!("{}. {f}", i + 1);
				}
			}
			9 => {
				let input: String = match inputs("Write the fortune.\n> ") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				match writeln!(
					match std::fs::OpenOptions::new()
						.create(true)
						.append(true)
						.open("nullweb.fortune")
					{
						Ok(value) => value,
						Err(err) => {
							println!("Failed to open fortune file:\n{err}");
							continue;
						}
					},
					"%\n{}",
					input
				) {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to write to fortune file:\n{err}");
						continue;
					}
				};
				match std::process::Command::new("strfile")
					.args(["nullweb.fortune", "nullweb.fortune.dat"])
					.output()
				{
					Ok(_) => println!("Added fortune: {input}"),
					Err(err) => {
						println!("Saved fortune, but strfile failed:\n{err}");
						continue;
					}
				}
			}
			10 => {
				let input: i64 = match inputi("Which fortune do you want to delete?\n> ") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to get input:\n{err}");
						continue;
					}
				};

				let file: &std::path::Path = std::path::Path::new("nullweb.fortune");
				if !file.try_exists().unwrap_or(false) {
					match std::fs::write(
						file,
						"KingNullboy screwed something up, and now this is the only fortune forever.",
					) {
						Ok(value) => value,
						Err(err) => {
							println!("Failed to create fallback fortune file:\n{err}");
							continue;
						}
					};
				}
				let mut fortune: Vec<String> = match std::fs::read_to_string(file) {
					Ok(value) => value,
					Err(err) => format!("Failed to read fortune:\n{err}"),
				}
				.split("\n%\n")
				.map(|e| e.trim().to_string())
				.collect::<Vec<String>>();

				if input < 1 || input > fortune.len() as i64 {
					println!("That number is not within 1 and {}.", fortune.len());
					continue;
				}

				fortune.remove(input as usize - 1);
				match std::fs::write("nullweb.fortune", fortune.join("\n%\n") + "\n") {
					Ok(value) => value,
					Err(err) => {
						println!("Failed to write to fortune file:\n{err}");
						continue;
					}
				}
				match std::process::Command::new("strfile")
					.args(["nullweb.fortune", "nullweb.fortune.dat"])
					.output()
				{
					Ok(_) => println!("Deleted fortune: {input}"),
					Err(err) => {
						println!("Deleted fortune, but strfile failed:\n{err}");
						continue;
					}
				}
			}
			11 => break,
			_ => println!("That's not an option."),
		}
	}
}
