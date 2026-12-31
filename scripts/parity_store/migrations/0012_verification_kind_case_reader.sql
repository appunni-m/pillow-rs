CREATE FUNCTION parity_load_surface_case_batch_kind(
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_after_case_id TEXT,
    p_profile_id TEXT,
    p_surface_id TEXT,
    p_verification_kind TEXT,
    p_case_ids TEXT[],
    p_limit INTEGER,
    p_validate_snapshot BOOLEAN,
    p_source_ref TEXT,
    p_manifest_digest BYTEA,
    p_manifest_schema TEXT,
    p_importer_identity TEXT
)
RETURNS TABLE (
    row_kind TEXT,
    case_id TEXT,
    slot_kind TEXT,
    slot_index INTEGER,
    slot_name TEXT,
    text0 TEXT,
    text1 TEXT,
    text2 TEXT,
    text3 TEXT,
    integer0 BIGINT,
    integer1 BIGINT,
    integer2 BIGINT,
    integer3 BIGINT,
    boolean0 BOOLEAN,
    numeric0 NUMERIC,
    bytes0 BYTEA,
    bytes1 BYTEA,
    bytes2 BYTEA,
    integer_array INTEGER[],
    has_more BOOLEAN
)
LANGUAGE SQL
STABLE
AS $function$
WITH selected AS MATERIALIZED (
    SELECT array_agg(candidate.case_id ORDER BY candidate.case_id) AS case_ids,
           max(candidate.case_id) AS last_case_id
    FROM (
        SELECT image_case.case_id
        FROM parity_case AS image_case
        WHERE image_case.project_id = p_project_id
          AND image_case.specification_digest = p_specification_digest
          AND (p_after_case_id IS NULL OR image_case.case_id > p_after_case_id)
          AND (p_surface_id IS NULL OR image_case.surface_id = p_surface_id)
          AND (p_verification_kind IS NULL OR image_case.verification_kind = p_verification_kind)
          AND (p_case_ids IS NULL OR image_case.case_id = ANY(p_case_ids))
          AND (
              p_profile_id IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM parity_case_profile AS profile_case
                  WHERE profile_case.project_id = image_case.project_id
                    AND profile_case.specification_digest = image_case.specification_digest
                    AND profile_case.case_id = image_case.case_id
                    AND profile_case.profile_id = p_profile_id
              )
          )
        ORDER BY image_case.case_id
        LIMIT LEAST(GREATEST(p_limit, 1), 100)
    ) AS candidate
), loaded AS MATERIALIZED (
    SELECT *
    FROM parity_load_case_batch(
        p_project_id,
        p_specification_digest,
        p_after_case_id,
        p_profile_id,
        COALESCE((SELECT selected.case_ids FROM selected), ARRAY[]::TEXT[]),
        p_limit,
        p_validate_snapshot,
        p_source_ref,
        p_manifest_digest,
        p_manifest_schema,
        p_importer_identity
    )
)
SELECT loaded.row_kind,
       loaded.case_id,
       loaded.slot_kind,
       loaded.slot_index,
       loaded.slot_name,
       loaded.text0,
       loaded.text1,
       loaded.text2,
       loaded.text3,
       loaded.integer0,
       loaded.integer1,
       loaded.integer2,
       loaded.integer3,
       loaded.boolean0,
       loaded.numeric0,
       loaded.bytes0,
       loaded.bytes1,
       loaded.bytes2,
       loaded.integer_array,
       CASE
           WHEN loaded.row_kind <> 'page' THEN loaded.has_more
           WHEN selected.last_case_id IS NULL THEN FALSE
           ELSE EXISTS (
               SELECT 1
               FROM parity_case AS later_case
               WHERE later_case.project_id = p_project_id
                 AND later_case.specification_digest = p_specification_digest
                 AND later_case.case_id > selected.last_case_id
                 AND (p_surface_id IS NULL OR later_case.surface_id = p_surface_id)
                 AND (p_verification_kind IS NULL OR later_case.verification_kind = p_verification_kind)
                 AND (p_case_ids IS NULL OR later_case.case_id = ANY(p_case_ids))
                 AND (
                     p_profile_id IS NULL
                     OR EXISTS (
                         SELECT 1
                         FROM parity_case_profile AS profile_case
                         WHERE profile_case.project_id = later_case.project_id
                           AND profile_case.specification_digest = later_case.specification_digest
                           AND profile_case.case_id = later_case.case_id
                           AND profile_case.profile_id = p_profile_id
                     )
                 )
           )
       END AS has_more
FROM loaded
CROSS JOIN selected
$function$;
