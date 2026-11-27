-- Replaces Guard and hades-auth with Lighthouse's own email/password sign-in and RFC 9421 HTTP Message Signatures.
-- New databases get this from create_tables.sql.
-- Existing accounts have no password yet: they set one through "Forgot password?" (an emailed reset link), or an
-- admin sets one with `lighthouse reset-password <email>`.
USE lighthouse;

CREATE TABLE IF NOT EXISTS passwords (
    account_id VARCHAR(255) PRIMARY KEY,
    password_hash TEXT NOT NULL,
    updated BIGINT NULL,
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

CREATE TABLE IF NOT EXISTS password_resets (
    id CHAR(64) PRIMARY KEY,
    account_id VARCHAR(255) NOT NULL,
    created BIGINT NULL,
    expires BIGINT NOT NULL,
    INDEX (account_id),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

-- Devices enrolled under hades-auth hold P-521 keys, which can't sign the new ed25519 signatures, so they can no
-- longer authenticate. They're harmless to keep (verification just fails), but you can clear them out:
-- DELETE FROM device;
