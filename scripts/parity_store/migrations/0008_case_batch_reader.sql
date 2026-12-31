CREATE FUNCTION parity_load_case_batch(
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_after_case_id TEXT,
    p_profile_id TEXT,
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
WITH RECURSIVE snapshot_validation AS MATERIALIZED (
    SELECT NOT p_validate_snapshot OR (
        EXISTS (
            SELECT 1
            FROM parity_specification AS specification
            WHERE specification.project_id = p_project_id
              AND specification.specification_digest = p_specification_digest
              AND specification.source_ref = p_source_ref
              AND specification.schema_id = p_manifest_schema
        )
        AND EXISTS (
            SELECT 1
            FROM parity_specification_document AS manifest_document
            WHERE manifest_document.project_id = p_project_id
              AND manifest_document.specification_digest = p_specification_digest
              AND manifest_document.source_path = p_source_ref
              AND manifest_document.document_sha256 = p_manifest_digest
        )
        AND EXISTS (
            SELECT 1
            FROM parity_completed_case_import AS completed
            WHERE completed.project_id = p_project_id
              AND completed.specification_digest = p_specification_digest
              AND completed.importer_identity = p_importer_identity
              AND completed.case_count = (
                  SELECT COUNT(*)
                  FROM parity_case AS all_cases
                  WHERE all_cases.project_id = p_project_id
                    AND all_cases.specification_digest = p_specification_digest
              )
              AND completed.document_count = (
                  SELECT COUNT(*)
                  FROM parity_completed_case_import_document AS imported_document
                  WHERE imported_document.project_id = p_project_id
                    AND imported_document.specification_digest = p_specification_digest
                    AND imported_document.importer_identity = p_importer_identity
              )
              AND completed.document_count = (
                  SELECT GREATEST(COUNT(*) - 1, 0)
                  FROM parity_specification_document AS source_document
                  WHERE source_document.project_id = p_project_id
                    AND source_document.specification_digest = p_specification_digest
              )
              AND completed.case_count = COALESCE((
                  SELECT SUM(imported_document.case_count)
                  FROM parity_completed_case_import_document AS imported_document
                  WHERE imported_document.project_id = p_project_id
                    AND imported_document.specification_digest = p_specification_digest
                    AND imported_document.importer_identity = p_importer_identity
              ), 0)
              AND NOT EXISTS (
                  SELECT 1
                  FROM parity_completed_case_import_document AS imported_document
                  LEFT JOIN parity_specification_document AS source_document
                    ON source_document.project_id = imported_document.project_id
                   AND source_document.specification_digest = imported_document.specification_digest
                   AND source_document.source_path = imported_document.source_path
                  WHERE imported_document.project_id = p_project_id
                    AND imported_document.specification_digest = p_specification_digest
                    AND imported_document.importer_identity = p_importer_identity
                    AND (
                        source_document.document_sha256 IS NULL
                        OR source_document.document_sha256 <> imported_document.document_sha256
                        OR imported_document.case_count <> (
                            SELECT COUNT(*)
                            FROM parity_case AS document_cases
                            WHERE document_cases.project_id = p_project_id
                              AND document_cases.specification_digest = p_specification_digest
                              AND document_cases.source_document = imported_document.source_path
                              AND document_cases.source_document_digest = imported_document.document_sha256
                        )
                    )
              )
              AND NOT EXISTS (
                  SELECT 1
                  FROM parity_case AS imported_case
                  WHERE imported_case.project_id = p_project_id
                    AND imported_case.specification_digest = p_specification_digest
                    AND NOT EXISTS (
                        SELECT 1
                        FROM parity_completed_case_import_document AS imported_document
                        WHERE imported_document.project_id = imported_case.project_id
                          AND imported_document.specification_digest = imported_case.specification_digest
                          AND imported_document.importer_identity = p_importer_identity
                          AND imported_document.source_path = imported_case.source_document
                          AND imported_document.document_sha256 = imported_case.source_document_digest
                    )
              )
        )
    ) AS is_valid
), candidate_cases AS MATERIALIZED (
    SELECT c.*
    FROM parity_case AS c
    CROSS JOIN snapshot_validation AS snapshot
    WHERE c.project_id = p_project_id
      AND c.specification_digest = p_specification_digest
      AND snapshot.is_valid
      AND (p_after_case_id IS NULL OR c.case_id > p_after_case_id)
      AND (p_case_ids IS NULL OR c.case_id = ANY(p_case_ids))
      AND (
          p_profile_id IS NULL
          OR EXISTS (
              SELECT 1
              FROM parity_case_profile AS cp
              WHERE cp.project_id = c.project_id
                AND cp.specification_digest = c.specification_digest
                AND cp.case_id = c.case_id
                AND cp.profile_id = p_profile_id
          )
      )
    ORDER BY c.case_id
    LIMIT LEAST(GREATEST(p_limit, 1), 100)
), selected_cases AS MATERIALIZED (
    SELECT candidate.*
    FROM candidate_cases AS candidate
    ORDER BY candidate.case_id
    LIMIT LEAST(GREATEST(p_limit, 1), 100)
), page_state AS MATERIALIZED (
    -- Probe the index after the selected page without hydrating case 101.
    SELECT EXISTS (
        SELECT 1
        FROM parity_case AS c
        CROSS JOIN snapshot_validation AS snapshot
        WHERE c.project_id = p_project_id
          AND c.specification_digest = p_specification_digest
          AND snapshot.is_valid
          AND (p_after_case_id IS NULL OR c.case_id > p_after_case_id)
          AND (p_case_ids IS NULL OR c.case_id = ANY(p_case_ids))
          AND c.case_id > (SELECT max(case_id) FROM selected_cases)
          AND (
              p_profile_id IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM parity_case_profile AS cp
                  WHERE cp.project_id = c.project_id
                    AND cp.specification_digest = c.specification_digest
                    AND cp.case_id = c.case_id
                    AND cp.profile_id = p_profile_id
              )
          )
    ) AS has_more
), root_bindings AS (
    SELECT r.case_id, 'payload'::TEXT AS slot_kind,
           NULL::INTEGER AS slot_index, NULL::TEXT AS slot_name,
           r.value_id AS root_value_id
    FROM parity_case_root AS r
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT a.case_id, 'argument', a.step_ordinal, a.argument_name, a.value_id
    FROM parity_step_argument AS a
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT e.case_id, 'expected', e.observation_ordinal, e.step_id, e.value_id
    FROM parity_case_expected_observation AS e
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT f.case_id, 'fault', NULL::INTEGER, f.contract_id, f.fault_value_id
    FROM parity_case_fault_contract AS f
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
), value_tree(
    case_id, slot_kind, slot_index, slot_name, root_value_id,
    value_id, parent_value_id, child_ordinal, object_key
) AS (
    SELECT r.case_id, r.slot_kind, r.slot_index, r.slot_name,
           r.root_value_id, r.root_value_id, NULL::BIGINT,
           NULL::INTEGER, NULL::BYTEA
    FROM root_bindings AS r
    UNION ALL
    SELECT t.case_id, t.slot_kind, t.slot_index, t.slot_name,
           t.root_value_id, child.child_value_id, child.parent_value_id,
           child.child_ordinal, child.object_key
    FROM value_tree AS t
    JOIN parity_value_child AS child ON child.parent_value_id = t.value_id
), used_blobs AS (
    SELECT v.blob_sha256 AS digest
    FROM value_tree AS t
    JOIN parity_value AS v ON v.value_id = t.value_id
    WHERE v.blob_sha256 IS NOT NULL
    UNION
    SELECT packed.blob_sha256
    FROM value_tree AS t
    JOIN parity_value_numeric_array AS packed ON packed.value_id = t.value_id
    UNION
    SELECT a.content_sha256
    FROM parity_case_asset AS a
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    WHERE a.content_sha256 IS NOT NULL
), output_rows AS (
    SELECT 'snapshot-error'::TEXT AS row_kind, NULL::TEXT AS case_id,
           NULL::TEXT AS slot_kind, NULL::INTEGER AS slot_index,
           NULL::TEXT AS slot_name,
           'PostgreSQL parity snapshot is incomplete or does not match this manifest'::TEXT AS text0,
           NULL::TEXT AS text1, NULL::TEXT AS text2, NULL::TEXT AS text3,
           NULL::BIGINT AS integer0, NULL::BIGINT AS integer1,
           NULL::BIGINT AS integer2, NULL::BIGINT AS integer3,
           NULL::BOOLEAN AS boolean0, NULL::NUMERIC AS numeric0,
           NULL::BYTEA AS bytes0, NULL::BYTEA AS bytes1,
           NULL::BYTEA AS bytes2, NULL::INTEGER[] AS integer_array
    FROM snapshot_validation AS snapshot
    WHERE NOT snapshot.is_valid
    UNION ALL
    SELECT 'case'::TEXT AS row_kind, c.case_id,
           NULL::TEXT AS slot_kind, NULL::INTEGER AS slot_index,
           NULL::TEXT AS slot_name,
           c.surface_id::TEXT AS text0, c.operation_id::TEXT AS text1,
           c.verification_kind::TEXT AS text2, c.source_document::TEXT AS text3,
           c.source_ordinal::BIGINT AS integer0, c.estimated_bytes::BIGINT AS integer1,
           NULL::BIGINT AS integer2, NULL::BIGINT AS integer3,
           NULL::BOOLEAN AS boolean0, NULL::NUMERIC AS numeric0,
           c.source_document_digest AS bytes0, c.case_digest AS bytes1,
           document.document_sha256 AS bytes2, NULL::INTEGER[] AS integer_array
    FROM selected_cases AS c
    LEFT JOIN parity_specification_document AS document
      ON document.project_id = c.project_id
     AND document.specification_digest = c.specification_digest
     AND document.source_path = c.source_document
    UNION ALL
    SELECT 'dimension', d.case_id, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           d.dimension_name::TEXT, d.value_kind::TEXT, NULL::TEXT, NULL::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           d.boolean_value, d.integer_value, d.text_value, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_dimension AS d
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'requirement', r.case_id, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           r.requirement_id::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_requirement AS r
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'profile', p.case_id, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           p.profile_id::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_profile AS p
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'step', s.case_id, NULL::TEXT, s.step_ordinal, NULL::TEXT,
           s.step_id::TEXT, s.surface_id::TEXT, s.operation_id::TEXT,
           s.receiver_step_id::TEXT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BIGINT, NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA,
           NULL::BYTEA, NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_step AS s
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'selector', s.case_id, NULL::TEXT, s.observation_ordinal, NULL::TEXT,
           s.step_id::TEXT, s.field_path::TEXT, NULL::TEXT, NULL::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_observation_selector AS s
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'fault', f.case_id, 'fault'::TEXT, NULL::INTEGER, NULL::TEXT,
           f.contract_id::TEXT, f.injection_point::TEXT, NULL::TEXT, NULL::TEXT,
           f.fault_value_id::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_fault_contract AS f
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'asset', a.case_id, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           a.asset_id::TEXT, a.asset_kind::TEXT, a.locator::TEXT, a.media_type::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, a.expected_sha256, a.content_sha256,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_case_asset AS a
    JOIN selected_cases AS c USING (project_id, specification_digest, case_id)
    UNION ALL
    SELECT 'value-root', r.case_id, r.slot_kind, r.slot_index, r.slot_name,
           NULL::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           r.root_value_id::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM root_bindings AS r
    UNION ALL
    SELECT 'value-node', t.case_id, t.slot_kind, t.slot_index, t.slot_name,
           v.value_kind::TEXT, v.reference_id::TEXT, packed.array_dtype::TEXT,
           NULL::TEXT, t.root_value_id::BIGINT, t.value_id::BIGINT,
           t.parent_value_id::BIGINT, t.child_ordinal::BIGINT,
           v.boolean_value, v.integer_value, v.text_value, v.float64_bits,
           COALESCE(packed.blob_sha256, v.blob_sha256), packed.array_shape
    FROM value_tree AS t
    JOIN parity_value AS v ON v.value_id = t.value_id
    LEFT JOIN parity_value_numeric_array AS packed ON packed.value_id = t.value_id
    UNION ALL
    SELECT 'value-child', t.case_id, t.slot_kind, t.slot_index, t.slot_name,
           NULL::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           t.root_value_id::BIGINT, t.parent_value_id::BIGINT,
           t.child_ordinal::BIGINT, t.value_id::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, t.object_key, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
    FROM value_tree AS t
    WHERE t.parent_value_id IS NOT NULL
    UNION ALL
    SELECT 'blob', NULL::TEXT, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           b.compression::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           b.raw_length::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, b.sha256, b.payload,
           NULL::BYTEA, NULL::INTEGER[]
    FROM parity_blob AS b
    JOIN used_blobs AS used ON used.digest = b.sha256
    UNION ALL
    SELECT 'page'::TEXT, NULL::TEXT, NULL::TEXT, NULL::INTEGER, NULL::TEXT,
           NULL::TEXT, NULL::TEXT, NULL::TEXT, NULL::TEXT,
           NULL::BIGINT, NULL::BIGINT, NULL::BIGINT, NULL::BIGINT,
           NULL::BOOLEAN, NULL::NUMERIC, NULL::BYTEA, NULL::BYTEA,
           NULL::BYTEA, NULL::INTEGER[]
)
SELECT output_rows.*, page_state.has_more
FROM output_rows
CROSS JOIN page_state
ORDER BY case_id NULLS LAST, row_kind, slot_index, slot_name;
$function$;
