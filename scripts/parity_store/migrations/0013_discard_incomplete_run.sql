CREATE FUNCTION parity_discard_compact_run(p_run_id TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
AS $function$
DECLARE
    deleted_count INTEGER := 0;
BEGIN
    IF EXISTS (
        SELECT 1
        FROM parity_compact_run
        WHERE run_id = p_run_id AND success_count IS NOT NULL
    ) THEN
        RETURN FALSE;
    END IF;

    DELETE FROM parity_compact_failure WHERE run_id = p_run_id;
    DELETE FROM parity_compact_run WHERE run_id = p_run_id;
    GET DIAGNOSTICS deleted_count = ROW_COUNT;

    DELETE FROM parity_compact_error AS error
    WHERE NOT EXISTS (
        SELECT 1
        FROM parity_compact_failure AS failure
        WHERE failure.error_signature = error.error_signature
    );

    RETURN deleted_count = 1;
END
$function$;
