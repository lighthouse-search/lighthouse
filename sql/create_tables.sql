-- Lighthouse's MySQL/MariaDB tables. Matches server/src/tables.rs.
-- New databases: run this. Existing ones: run the files in migrations/ that are newer than your database.
CREATE DATABASE IF NOT EXISTS lighthouse;
USE lighthouse;

CREATE TABLE IF NOT EXISTS accounts (
    id VARCHAR(255) PRIMARY KEY,
    name TEXT NULL,
    username TEXT NULL,
    email VARCHAR(254) NULL UNIQUE,
    profile_pic TEXT NULL,
    pronouns TEXT NULL,
    created BIGINT NULL,
    locked BOOLEAN NULL DEFAULT FALSE,
    suspended BOOLEAN NULL DEFAULT FALSE,
    -- Can use the admin APIs (/api/native-v1/admin/*, account/list).
    admin BOOLEAN NOT NULL DEFAULT FALSE
);

-- Password hashes live apart from accounts so they can't end up in an account response by accident.
CREATE TABLE IF NOT EXISTS passwords (
    account_id VARCHAR(255) PRIMARY KEY,
    -- Argon2id PHC string (includes the salt and parameters).
    password_hash TEXT NOT NULL,
    updated BIGINT NULL,
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

-- id is the SHA-256 (hex) of the reset token emailed to the person.
CREATE TABLE IF NOT EXISTS password_resets (
    id CHAR(64) PRIMARY KEY,
    account_id VARCHAR(255) NOT NULL,
    created BIGINT NULL,
    expires BIGINT NOT NULL,
    INDEX (account_id),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

-- A signed-in browser (or other client). Its requests carry RFC 9421 signatures with keyid = id.
CREATE TABLE IF NOT EXISTS device (
    id VARCHAR(255) PRIMARY KEY,
    account_id VARCHAR(255) NOT NULL,
    name TEXT NULL,
    -- Raw 32-byte ed25519 public key, base64.
    public_key TEXT NOT NULL,
    created BIGINT NOT NULL,
    INDEX (account_id),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

CREATE TABLE IF NOT EXISTS crawler_queue (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    url TEXT NULL,
    referrer TEXT NULL,
    -- considering, pending, crawling, crawled, blocked (outside [crawl] allowed_domains),
    -- disallowed (by the site's robots.txt or Content-Signal), failed
    status VARCHAR(32) NULL,
    crawling_node TEXT NULL,
    crawling_since BIGINT NULL,
    created BIGINT NOT NULL,
    -- How many more links to follow from this page (`lighthouse crawl --depth`); NULL: no limit.
    depth INT NULL,
    INDEX (status, created)
);
