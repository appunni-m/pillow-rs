-- Collect output roots before dropping the legacy result tables. Input values
-- remain referenced by the case relations and must stay in the value store.
-- Index referencing columns so value cleanup checks each FK by key rather than
-- rescanning every case argument and expected observation for each output.
CREATE INDEX parity_step_argument_value_id_idx
    ON parity_step_argument (value_id);
CREATE INDEX parity_case_expected_observation_value_id_idx
    ON parity_case_expected_observation (value_id);
CREATE INDEX parity_case_fault_contract_value_id_idx
    ON parity_case_fault_contract (fault_value_id);
CREATE INDEX parity_value_blob_sha256_idx
    ON parity_value (blob_sha256) WHERE blob_sha256 IS NOT NULL;
CREATE INDEX parity_value_numeric_array_blob_sha256_idx
    ON parity_value_numeric_array (blob_sha256);
CREATE INDEX parity_case_asset_content_sha256_idx
    ON parity_case_asset (content_sha256) WHERE content_sha256 IS NOT NULL;

CREATE TEMP TABLE parity_legacy_output_value (
    value_id BIGINT PRIMARY KEY
) ON COMMIT DROP;
CREATE TEMP TABLE parity_legacy_output_frontier (
    value_id BIGINT PRIMARY KEY
) ON COMMIT DROP;
CREATE TEMP TABLE parity_legacy_output_next_frontier (
    value_id BIGINT PRIMARY KEY
) ON COMMIT DROP;

INSERT INTO parity_legacy_output_value (value_id)
SELECT value_id FROM parity_observation WHERE value_id IS NOT NULL
UNION
SELECT value_id FROM parity_execution_details
UNION
SELECT source_value_id FROM parity_difference WHERE source_value_id IS NOT NULL
UNION
SELECT target_value_id FROM parity_difference WHERE target_value_id IS NOT NULL;
INSERT INTO parity_legacy_output_frontier (value_id)
SELECT value_id FROM parity_legacy_output_value;
ANALYZE parity_legacy_output_frontier;

-- Walk only values referenced by old run outputs. Walking all stored values
-- repeatedly made migration cost scale with the entire input corpus.
DO $migration$
DECLARE
    new_frontier_count INTEGER;
    depth INTEGER := 0;
BEGIN
    SET LOCAL work_mem = '128MB';
    SET LOCAL enable_seqscan = off;

    LOOP
        TRUNCATE parity_legacy_output_next_frontier;
        INSERT INTO parity_legacy_output_next_frontier (value_id)
        SELECT child.child_value_id
        FROM parity_value_child AS child
        JOIN parity_legacy_output_frontier AS parent
          ON parent.value_id = child.parent_value_id
        LEFT JOIN parity_legacy_output_value AS seen
          ON seen.value_id = child.child_value_id
        WHERE seen.value_id IS NULL;
        GET DIAGNOSTICS new_frontier_count = ROW_COUNT;
        EXIT WHEN new_frontier_count = 0;

        depth := depth + 1;
        IF depth > 128 THEN
            RAISE EXCEPTION 'legacy output value tree exceeds the 128-level limit';
        END IF;

        INSERT INTO parity_legacy_output_value (value_id)
        SELECT value_id FROM parity_legacy_output_next_frontier;
        TRUNCATE parity_legacy_output_frontier;
        INSERT INTO parity_legacy_output_frontier (value_id)
        SELECT value_id FROM parity_legacy_output_next_frontier;
        ANALYZE parity_legacy_output_frontier;
    END LOOP;
END
$migration$;

DROP TABLE parity_difference;
DROP TABLE parity_comparison;
DROP TABLE parity_execution_details;
DROP TABLE parity_observation;
DROP TABLE parity_run_error;
DROP TABLE parity_batch_case;
DROP TABLE parity_batch;
DROP TABLE parity_run_profile;
DROP TABLE parity_run_comparator;
DROP TABLE parity_run_oracle;
DROP TABLE parity_run_case;
DROP TABLE parity_execution;
DROP TABLE parity_run;
DROP TABLE parity_implementation_attribute;
DROP TABLE parity_implementation_identity;

-- Delete every old output value, including its descendants. Case-input roots
-- are disjoint trees and remain protected by their foreign keys.
DELETE FROM parity_value AS value
USING parity_legacy_output_value AS output
WHERE value.value_id = output.value_id;

DELETE FROM parity_blob AS blob
WHERE NOT EXISTS (
    SELECT 1 FROM parity_value AS value
    WHERE value.blob_sha256 = blob.sha256
)
AND NOT EXISTS (
    SELECT 1 FROM parity_value_numeric_array AS numeric_array
    WHERE numeric_array.blob_sha256 = blob.sha256
)
AND NOT EXISTS (
    SELECT 1 FROM parity_case_asset AS asset
    WHERE asset.content_sha256 = blob.sha256
);

DELETE FROM parity_compact_failure AS failure
USING parity_compact_run AS run
WHERE failure.run_id = run.run_id
  AND run.success_count IS NULL;

DELETE FROM parity_compact_run
WHERE success_count IS NULL;

DELETE FROM parity_compact_error AS error
WHERE NOT EXISTS (
    SELECT 1 FROM parity_compact_failure AS failure
    WHERE failure.error_signature = error.error_signature
);
