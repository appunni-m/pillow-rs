-- Keep only rerunnable failure selection and one completed success count.
-- Per-case outputs, observations, traces, and comparisons are not retained.
CREATE TABLE parity_compact_run (
    run_id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    specification_digest BYTEA NOT NULL,
    target_profile TEXT NOT NULL,
    success_count BIGINT CHECK (success_count >= 0),
    UNIQUE (run_id, project_id, specification_digest),
    FOREIGN KEY (project_id, specification_digest)
        REFERENCES parity_specification(project_id, specification_digest),
    FOREIGN KEY (project_id, specification_digest, target_profile)
        REFERENCES parity_target_profile(project_id, specification_digest, profile_id)
);

CREATE TABLE parity_compact_error (
    error_signature BYTEA PRIMARY KEY CHECK (octet_length(error_signature) = 32),
    error_kind TEXT NOT NULL CHECK (char_length(error_kind) <= 128),
    error_message TEXT NOT NULL CHECK (char_length(error_message) <= 512)
);

CREATE TABLE parity_compact_failure (
    run_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    specification_digest BYTEA NOT NULL,
    case_id TEXT NOT NULL,
    error_signature BYTEA NOT NULL REFERENCES parity_compact_error(error_signature),
    PRIMARY KEY (run_id, case_id),
    FOREIGN KEY (run_id, project_id, specification_digest)
        REFERENCES parity_compact_run(run_id, project_id, specification_digest)
        ON DELETE CASCADE,
    FOREIGN KEY (project_id, specification_digest, case_id)
        REFERENCES parity_case(project_id, specification_digest, case_id)
);

CREATE INDEX parity_compact_failure_signature_idx
    ON parity_compact_failure(error_signature);

CREATE FUNCTION parity_create_compact_run(
    p_run_id TEXT,
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_target_profile TEXT
)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
BEGIN
    IF p_run_id IS NULL
       OR p_run_id !~ '^[0-9a-f]{64}[.][1-9][0-9]{0,4}[.][0-9a-f]{32}$'
       OR octet_length(p_specification_digest) <> 32 THEN
        RETURN FALSE;
    END IF;
    IF split_part(p_run_id, '.', 2)::INTEGER > 10000 THEN
        RETURN FALSE;
    END IF;

    INSERT INTO parity_compact_run (
        run_id, project_id, specification_digest, target_profile
    )
    VALUES (p_run_id, p_project_id, p_specification_digest, p_target_profile)
    ON CONFLICT (run_id) DO NOTHING;

    RETURN EXISTS (
        SELECT 1 FROM parity_compact_run
        WHERE run_id = p_run_id
          AND project_id = p_project_id
          AND specification_digest = p_specification_digest
          AND target_profile = p_target_profile
          AND success_count IS NULL
    );
END
$function$;

CREATE FUNCTION parity_record_compact_result_batch(
    p_run_id TEXT,
    p_case_ids TEXT[],
    p_error_signatures BYTEA[],
    p_error_kinds TEXT[],
    p_error_messages TEXT[]
)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
DECLARE
    supplied_count INTEGER;
BEGIN
    supplied_count := COALESCE(cardinality(p_case_ids), 0);
    IF supplied_count NOT BETWEEN 1 AND 100
       OR COALESCE(cardinality(p_error_signatures), 0) <> supplied_count
       OR COALESCE(cardinality(p_error_kinds), 0) <> supplied_count
       OR COALESCE(cardinality(p_error_messages), 0) <> supplied_count
       OR (SELECT COUNT(DISTINCT case_id) FROM unnest(p_case_ids) AS ids(case_id)) <> supplied_count
       OR NOT EXISTS (
            SELECT 1 FROM parity_compact_run
            WHERE run_id = p_run_id AND success_count IS NULL
       )
       OR EXISTS (
            SELECT 1
            FROM parity_compact_run AS run
            CROSS JOIN unnest(p_case_ids) AS supplied(case_id)
            WHERE run.run_id = p_run_id
              AND NOT EXISTS (
                  SELECT 1
                  FROM parity_case_profile AS profile_case
                  WHERE profile_case.project_id = run.project_id
                    AND profile_case.specification_digest = run.specification_digest
                    AND profile_case.case_id = supplied.case_id
                    AND profile_case.profile_id = run.target_profile
              )
       ) THEN
        RETURN FALSE;
    END IF;

    INSERT INTO parity_compact_error (error_signature, error_kind, error_message)
    SELECT DISTINCT supplied.error_signature, supplied.error_kind, supplied.error_message
    FROM unnest(p_case_ids, p_error_signatures, p_error_kinds, p_error_messages)
         AS supplied(case_id, error_signature, error_kind, error_message)
    ON CONFLICT (error_signature) DO NOTHING;

    IF EXISTS (
        SELECT 1
        FROM unnest(p_case_ids, p_error_signatures, p_error_kinds, p_error_messages)
             AS supplied(case_id, error_signature, error_kind, error_message)
        JOIN parity_compact_error AS error USING (error_signature)
        WHERE error.error_kind <> supplied.error_kind
           OR error.error_message <> supplied.error_message
    ) THEN
        RAISE EXCEPTION 'compact parity error digest collision';
    END IF;

    INSERT INTO parity_compact_failure (
        run_id, project_id, specification_digest, case_id, error_signature
    )
    SELECT p_run_id, run.project_id, run.specification_digest,
           supplied.case_id, supplied.error_signature
    FROM parity_compact_run AS run
    CROSS JOIN unnest(p_case_ids, p_error_signatures, p_error_kinds, p_error_messages)
         AS supplied(case_id, error_signature, error_kind, error_message)
    WHERE run.run_id = p_run_id AND run.success_count IS NULL
    ON CONFLICT (run_id, case_id) DO NOTHING;

    IF EXISTS (
        SELECT 1
        FROM unnest(p_case_ids, p_error_signatures, p_error_kinds, p_error_messages)
             AS supplied(case_id, error_signature, error_kind, error_message)
        LEFT JOIN parity_compact_failure AS failure
          ON failure.run_id = p_run_id AND failure.case_id = supplied.case_id
        WHERE failure.case_id IS NULL
           OR failure.error_signature <> supplied.error_signature
    ) THEN
        RAISE EXCEPTION 'compact parity failure conflicts with an existing run record';
    END IF;

    RETURN TRUE;
END
$function$;

CREATE FUNCTION parity_finish_compact_run(
    p_run_id TEXT,
    p_success_count BIGINT
)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
DECLARE
    updated_count INTEGER;
    selected_count INTEGER;
    failed_count BIGINT;
BEGIN
    IF p_success_count IS NULL OR p_success_count < 0 THEN
        RETURN FALSE;
    END IF;
    IF p_run_id IS NULL
       OR p_run_id !~ '^[0-9a-f]{64}[.][1-9][0-9]{0,4}[.][0-9a-f]{32}$' THEN
        RETURN FALSE;
    END IF;

    SELECT split_part(run.run_id, '.', 2)::INTEGER
    INTO selected_count
    FROM parity_compact_run AS run
    WHERE run.run_id = p_run_id;
    IF NOT FOUND OR selected_count NOT BETWEEN 1 AND 10000 THEN
        RETURN FALSE;
    END IF;
    SELECT COUNT(*)
    INTO failed_count
    FROM parity_compact_failure AS failure
    WHERE failure.run_id = p_run_id;
    IF p_success_count + failed_count <> selected_count THEN
        RETURN FALSE;
    END IF;

    UPDATE parity_compact_run
    SET success_count = p_success_count
    WHERE run_id = p_run_id AND success_count IS NULL;
    GET DIAGNOSTICS updated_count = ROW_COUNT;
    IF updated_count = 1 THEN
        RETURN TRUE;
    END IF;

    RETURN EXISTS (
        SELECT 1 FROM parity_compact_run
        WHERE run_id = p_run_id AND success_count = p_success_count
    );
END
$function$;

CREATE FUNCTION parity_discard_compact_run(p_run_id TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
DECLARE
    deleted_count INTEGER := 0;
BEGIN
    IF EXISTS (
        SELECT 1 FROM parity_compact_run
        WHERE run_id = p_run_id AND success_count IS NOT NULL
    ) THEN
        RETURN FALSE;
    END IF;

    DELETE FROM parity_compact_run
    WHERE run_id = p_run_id AND success_count IS NULL;
    GET DIAGNOSTICS deleted_count = ROW_COUNT;

    DELETE FROM parity_compact_error AS error
    WHERE NOT EXISTS (
        SELECT 1 FROM parity_compact_failure AS failure
        WHERE failure.error_signature = error.error_signature
    );

    RETURN deleted_count = 1;
END
$function$;

CREATE FUNCTION parity_load_compact_failure_page(
    p_run_id TEXT,
    p_after_case_id TEXT,
    p_limit INTEGER
)
RETURNS TABLE(case_id TEXT, error_kind TEXT, error_message TEXT)
LANGUAGE SQL
STABLE
AS $function$
    SELECT failure.case_id, error.error_kind, error.error_message
    FROM parity_compact_failure AS failure
    JOIN parity_compact_error AS error USING (error_signature)
    WHERE failure.run_id = p_run_id
      AND (p_after_case_id IS NULL OR failure.case_id > p_after_case_id)
    ORDER BY failure.case_id
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 1), 1), 100)
$function$;
