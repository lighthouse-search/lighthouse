use crate::globals::environment_variables;
use crate::structs::*;

use crate::CONFIG_VALUE;

pub fn create_database_url(username: String, password: String, hostname: String, port: u16, database: String) -> String {
    return format!("mysql://{}:{}@{}:{}/{}", username, password, hostname, port, database);
}

pub fn get_default_database_url() -> String {
    let sql: Config_database_mysql = CONFIG_VALUE.database.clone().expect("Missing CONFIG_VALUE.DATABASE").mysql.expect("Failed to parse CONFIG_VALUE.DATABASE.MYSQL");

    let password_env = environment_variables::get(&sql.password_env.clone().expect("config.sql.password_env is missing.")).expect(&format!("The environment variable specified in config.sql.password_env ('{:?}') is missing.", sql.password_env.clone()));

    let username = sql.username.expect("Missing username.");
    let hostname = sql.hostname.expect("Missing hostname.");
    let port = sql.port.expect("Missing port.");
    let database = sql.database.expect("Missing database.");

    return create_database_url(username, password_env, hostname, port, database);
}
