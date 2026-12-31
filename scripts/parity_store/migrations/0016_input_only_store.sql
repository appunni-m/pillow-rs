-- Run outcomes are transient. Keep only the immutable parity input catalog.
DROP FUNCTION IF EXISTS parity_discard_compact_run(TEXT);
DROP FUNCTION IF EXISTS parity_finish_compact_run(TEXT, BIGINT);
DROP FUNCTION IF EXISTS parity_record_compact_result_batch(
    TEXT, TEXT[], BYTEA[], TEXT[], TEXT[]
);

DROP TABLE IF EXISTS parity_difference;
DROP TABLE IF EXISTS parity_comparison;
DROP TABLE IF EXISTS parity_observation;
DROP TABLE IF EXISTS parity_execution_details;
DROP TABLE IF EXISTS parity_execution;
DROP TABLE IF EXISTS parity_batch_case;
DROP TABLE IF EXISTS parity_run_case;
DROP TABLE IF EXISTS parity_run_error;
DROP TABLE IF EXISTS parity_batch;
DROP TABLE IF EXISTS parity_run_profile;
DROP TABLE IF EXISTS parity_run_comparator;
DROP TABLE IF EXISTS parity_run_oracle;
DROP TABLE IF EXISTS parity_implementation_attribute;
DROP TABLE IF EXISTS parity_implementation_identity;
DROP TABLE IF EXISTS parity_run;

DROP TABLE IF EXISTS parity_compact_failure;
DROP TABLE IF EXISTS parity_compact_error;
DROP TABLE IF EXISTS parity_compact_run;
