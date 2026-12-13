-- Adds crawler_queue.depth: how many more links to follow from a page (`lighthouse crawl --depth`).
-- New databases get this from create_tables.sql.
-- URLs already in the queue get NULL, which means no limit, as before.
USE lighthouse;

ALTER TABLE crawler_queue ADD COLUMN depth INT NULL;
