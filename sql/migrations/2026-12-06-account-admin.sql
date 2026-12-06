-- Adds accounts.admin: only accounts with it set can use the admin APIs (/api/native-v1/admin/*, account/list).
-- New databases get this from create_tables.sql.
-- Nobody is an admin afterwards; make someone one with `lighthouse set-admin <email>`.
USE lighthouse;

ALTER TABLE accounts ADD COLUMN admin BOOLEAN NOT NULL DEFAULT FALSE;
