CREATE TABLE parity_compact_run (
    run_id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    specification_digest BYTEA NOT NULL,
    target_profile TEXT NOT NULL,
    selection_digest BYTEA NOT NULL CHECK (octet_length(selection_digest) = 32),
    success_count BIGINT CHECK (success_count >= 0),
    UNIQUE (run_id, project_id, specification_digest),
    FOREIGN KEY (project_id, specification_digest)
        REFERENCES parity_specification(project_id, specification_digest)
);

CREATE TABLE parity_compact_error (
    error_signature BYTEA PRIMARY KEY CHECK (octet_length(error_signature) = 32),
    error_kind TEXT NOT NULL,
    error_message TEXT NOT NULL
);

CREATE TABLE parity_compact_failure (
    run_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    specification_digest BYTEA NOT NULL,
    case_id TEXT NOT NULL,
    error_signature BYTEA NOT NULL REFERENCES parity_compact_error(error_signature),
    PRIMARY KEY (run_id, case_id),
    FOREIGN KEY (run_id, project_id, specification_digest)
        REFERENCES parity_compact_run(run_id, project_id, specification_digest),
    FOREIGN KEY (project_id, specification_digest, case_id)
        REFERENCES parity_case(project_id, specification_digest, case_id)
);

CREATE FUNCTION parity_record_compact_result_batch(
    p_run_id TEXT,
    p_case_ids TEXT[],
    p_error_signatures BYTEA[],
    p_error_kinds TEXT[],
    p_error_messages TEXT[]
)
RETURNS BOOLEAN
LANGUAGE SQL
AS $function$
WITH supplied AS MATERIALIZED (
    SELECT failure.case_id, failure.error_signature,
           failure.error_kind, failure.error_message
    FROM unnest(p_case_ids, p_error_signatures, p_error_kinds, p_error_messages)
         AS failure(case_id, error_signature, error_kind, error_message)
), running_run AS MATERIALIZED (
    SELECT run.project_id, run.specification_digest
    FROM parity_compact_run AS run
    WHERE run.run_id = p_run_id
      AND run.success_count IS NULL
      AND COALESCE(cardinality(p_case_ids), 0) BETWEEN 1 AND 100
      AND COALESCE(cardinality(p_error_signatures), 0) = COALESCE(cardinality(p_case_ids), 0)
      AND COALESCE(cardinality(p_error_kinds), 0) = COALESCE(cardinality(p_case_ids), 0)
      AND COALESCE(cardinality(p_error_messages), 0) = COALESCE(cardinality(p_case_ids), 0)
), stored_errors AS (
    INSERT INTO parity_compact_error (error_signature, error_kind, error_message)
    SELECT DISTINCT supplied.error_signature, supplied.error_kind, supplied.error_message
    FROM supplied
    CROSS JOIN running_run
    ON CONFLICT (error_signature) DO UPDATE
    SET error_kind = CASE
        WHEN parity_compact_error.error_kind = EXCLUDED.error_kind
         AND parity_compact_error.error_message = EXCLUDED.error_message
        THEN parity_compact_error.error_kind
        ELSE NULL
    END
    RETURNING error_signature
), stored_failures AS (
    INSERT INTO parity_compact_failure (
        run_id, project_id, specification_digest, case_id, error_signature
    )
    SELECT p_run_id, running_run.project_id, running_run.specification_digest,
           supplied.case_id, supplied.error_signature
    FROM supplied
    CROSS JOIN running_run
    JOIN stored_errors USING (error_signature)
    ON CONFLICT (run_id, case_id) DO NOTHING
    RETURNING case_id
)
SELECT EXISTS (SELECT 1 FROM running_run)
$function$;

CREATE FUNCTION parity_finish_compact_run(
    p_run_id TEXT,
    p_success_count BIGINT
)
RETURNS BOOLEAN
LANGUAGE SQL
AS $function$
WITH updated AS (
    UPDATE parity_compact_run
    SET success_count = p_success_count
    WHERE run_id = p_run_id AND success_count IS NULL
      AND p_success_count >= 0
    RETURNING run_id
)
SELECT EXISTS (SELECT 1 FROM updated)
$function$;
