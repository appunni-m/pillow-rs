-- Identify the exact case window without retaining selected case IDs.
ALTER TABLE parity_compact_run_v2
    ADD COLUMN selection_sha256 BYTEA,
    ADD CONSTRAINT parity_compact_run_v2_selection_identity_check
    CHECK (
        selection_sha256 IS NULL
        OR octet_length(selection_sha256) = 32
    );

DROP FUNCTION parity_create_compact_run_v2(TEXT, TEXT, BYTEA, TEXT, TEXT);

CREATE FUNCTION parity_create_compact_run_v2(
    p_run_id TEXT,
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_target_profile TEXT,
    p_execution_selector TEXT,
    p_selection_sha256 BYTEA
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
       OR octet_length(p_specification_digest) <> 32
       OR p_selection_sha256 IS NULL
       OR octet_length(p_selection_sha256) <> 32 THEN
        RETURN FALSE;
    END IF;
    INSERT INTO parity_compact_run_v2 (
        run_id, project_id, specification_digest, target_profile,
        execution_selector, selection_sha256
    ) VALUES (
        p_run_id, p_project_id, p_specification_digest, p_target_profile,
        p_execution_selector, p_selection_sha256
    ) ON CONFLICT (run_id) DO NOTHING;
    RETURN EXISTS (
        SELECT 1 FROM parity_compact_run_v2
        WHERE run_id = p_run_id
          AND project_id = p_project_id
          AND specification_digest = p_specification_digest
          AND target_profile = p_target_profile
          AND execution_selector = p_execution_selector
          AND selection_sha256 = p_selection_sha256
          AND success_count IS NULL
    );
END
$function$;
