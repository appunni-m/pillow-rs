-- Distinguish execution architecture/adapter without retaining raw run data.
ALTER TABLE parity_compact_run_v2
    ADD COLUMN execution_selector TEXT
    CHECK (
        execution_selector IS NULL
        OR (char_length(execution_selector) BETWEEN 1 AND 128)
    );

DROP FUNCTION parity_create_compact_run_v2(TEXT, TEXT, BYTEA, TEXT);

CREATE FUNCTION parity_create_compact_run_v2(
    p_run_id TEXT,
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_target_profile TEXT,
    p_execution_selector TEXT
)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
BEGIN
    IF p_run_id IS NULL OR p_run_id = ''
       OR p_project_id IS NULL OR p_project_id = ''
       OR p_target_profile IS NULL OR p_target_profile = ''
       OR p_execution_selector IS NULL
       OR char_length(p_execution_selector) NOT BETWEEN 1 AND 128
       OR p_specification_digest IS NULL
       OR octet_length(p_specification_digest) <> 32 THEN
        RETURN FALSE;
    END IF;
    INSERT INTO parity_compact_run_v2 (
        run_id, project_id, specification_digest, target_profile,
        execution_selector
    ) VALUES (
        p_run_id, p_project_id, p_specification_digest, p_target_profile,
        p_execution_selector
    ) ON CONFLICT (run_id) DO NOTHING;
    RETURN EXISTS (
        SELECT 1 FROM parity_compact_run_v2
        WHERE run_id = p_run_id
          AND project_id = p_project_id
          AND specification_digest = p_specification_digest
          AND target_profile = p_target_profile
          AND execution_selector = p_execution_selector
          AND success_count IS NULL
    );
END
$function$;
