-- The parity database is an immutable input catalog. Execution outcomes live
-- only in the runner process and its transient stdout stream.
DROP FUNCTION IF EXISTS parity_load_compact_failure_page(TEXT, TEXT, INTEGER);
DROP FUNCTION IF EXISTS parity_discard_compact_run(TEXT);
DROP FUNCTION IF EXISTS parity_finish_compact_run(TEXT, BIGINT);
DROP FUNCTION IF EXISTS parity_record_compact_result_batch(
    TEXT, TEXT[], BYTEA[], TEXT[], TEXT[]
);
DROP FUNCTION IF EXISTS parity_create_compact_run(TEXT, TEXT, BYTEA, TEXT);

DROP TABLE IF EXISTS parity_compact_failure;
DROP TABLE IF EXISTS parity_compact_error;
DROP TABLE IF EXISTS parity_compact_run;
