-- TODO(pillow-rs#3cyj): Do not apply until the restartable historical backfill
-- and hydration verification are implemented and complete.
-- Intern typed input values after the existing value graph has been migrated.
-- TODO(pillow-rs#bhwe): Backfill, merge, and verify existing value trees before
-- setting parity_value_interning_state.ready to TRUE.
-- TODO(pillow-rs#bhwe): Plan physical table compaction separately; row merges
-- only make pages reusable and must not trigger VACUUM FULL during parity runs.
ALTER TABLE parity_value
    ADD COLUMN value_digest BYTEA
    CHECK (value_digest IS NULL OR octet_length(value_digest) = 32);

CREATE UNIQUE INDEX parity_value_content_digest_idx
    ON parity_value(value_digest)
    WHERE value_digest IS NOT NULL;

CREATE TABLE parity_value_interning_state (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    ready BOOLEAN NOT NULL DEFAULT FALSE
);

INSERT INTO parity_value_interning_state (singleton, ready)
SELECT TRUE, NOT EXISTS (SELECT 1 FROM parity_value);

ALTER TABLE parity_value_child
    DROP CONSTRAINT parity_value_child_child_value_id_key;

ALTER TABLE parity_case_root
    DROP CONSTRAINT parity_case_root_value_id_key;

ALTER TYPE parity_input_batch_value
    ADD ATTRIBUTE value_digest BYTEA;

CREATE FUNCTION parity_insert_case_batch_interned(
    p_project_id TEXT,
    p_specification_digest BYTEA,
    p_cases parity_input_batch_case[],
    p_dimensions parity_input_batch_dimension[],
    p_requirements parity_input_batch_requirement[],
    p_profiles parity_input_batch_profile[],
    p_steps parity_input_batch_step[],
    p_selectors parity_input_batch_selector[],
    p_assets parity_input_batch_asset[],
    p_blobs parity_input_batch_blob[],
    p_values parity_input_batch_value[],
    p_value_children parity_input_batch_value_child[]
)
RETURNS INTEGER
LANGUAGE plpgsql
AS $function$
DECLARE
    inserted_count INTEGER := 0;
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM parity_value_interning_state
        WHERE singleton AND ready
    ) THEN
        RAISE EXCEPTION
            'typed value interning is not ready; migrate existing value trees first';
    END IF;
    IF cardinality(p_cases) > 100 THEN
        RAISE EXCEPTION 'case batch exceeds the 100-case write limit';
    END IF;
    IF octet_length(p_specification_digest) <> 32 THEN
        RAISE EXCEPTION 'specification digest must be SHA-256';
    END IF;
    IF EXISTS (
        SELECT 1
        FROM unnest(p_cases) AS input_case
        JOIN parity_case AS existing
          ON existing.project_id = p_project_id
         AND existing.specification_digest = p_specification_digest
         AND existing.case_id = input_case.case_id
        WHERE existing.case_digest <> input_case.case_digest
    ) THEN
        RAISE EXCEPTION 'case content changed under an unchanged specification';
    END IF;
    IF EXISTS (
        SELECT 1 FROM unnest(p_values) AS input_value
        WHERE input_value.value_digest IS NULL
           OR octet_length(input_value.value_digest) <> 32
    ) THEN
        RAISE EXCEPTION 'typed input node is missing its SHA-256 digest';
    END IF;

    CREATE TEMP TABLE IF NOT EXISTS parity_batch_new_case (
        case_id TEXT PRIMARY KEY
    ) ON COMMIT DROP;
    CREATE TEMP TABLE IF NOT EXISTS parity_batch_value_id (
        local_id BIGINT PRIMARY KEY,
        value_id BIGINT NOT NULL
    ) ON COMMIT DROP;
    TRUNCATE pg_temp.parity_batch_new_case, pg_temp.parity_batch_value_id;

    INSERT INTO parity_blob (sha256, raw_length, compression, payload)
    SELECT DISTINCT input_blob.sha256, input_blob.raw_length,
           input_blob.compression, input_blob.payload
    FROM unnest(p_blobs) AS input_blob
    ON CONFLICT (sha256) DO NOTHING;
    IF EXISTS (
        SELECT 1
        FROM unnest(p_blobs) AS input_blob
        JOIN parity_blob AS existing USING (sha256)
        WHERE existing.raw_length <> input_blob.raw_length
    ) THEN
        RAISE EXCEPTION 'content-addressed blob has a conflicting raw length';
    END IF;

    WITH incoming AS MATERIALIZED (
        SELECT (item).* FROM unnest(p_cases) AS item
    ), inserted AS (
        INSERT INTO parity_case (
            project_id, specification_digest, case_id, surface_id, operation_id,
            verification_kind, source_document, source_document_digest,
            source_ordinal, case_digest, estimated_bytes
        )
        SELECT p_project_id, p_specification_digest, case_id, surface_id,
               operation_id, verification_kind, source_document,
               source_document_digest, source_ordinal, case_digest, estimated_bytes
        FROM incoming
        ON CONFLICT (project_id, specification_digest, case_id) DO NOTHING
        RETURNING case_id
    )
    INSERT INTO pg_temp.parity_batch_new_case (case_id)
    SELECT case_id FROM inserted;
    GET DIAGNOSTICS inserted_count = ROW_COUNT;

    WITH incoming AS MATERIALIZED (
        SELECT input_value.*
        FROM unnest(p_values) AS input_value
        JOIN pg_temp.parity_batch_new_case AS new_case
          ON new_case.case_id = input_value.case_id
    ), unique_nodes AS MATERIALIZED (
        SELECT DISTINCT ON (value_digest) *
        FROM incoming
        ORDER BY value_digest, local_id
    )
    INSERT INTO parity_value (
        value_digest, value_kind, text_value, integer_value, boolean_value,
        float64_bits, blob_sha256, reference_id
    )
    SELECT value_digest, value_kind, text_value, integer_value, boolean_value,
           float64_bits,
           CASE WHEN array_dtype IS NULL THEN blob_sha256 END,
           reference_id
    FROM unique_nodes
    ON CONFLICT (value_digest) WHERE value_digest IS NOT NULL DO NOTHING;

    IF EXISTS (
        SELECT 1
        FROM unnest(p_values) AS input_value
        JOIN pg_temp.parity_batch_new_case AS new_case
          ON new_case.case_id = input_value.case_id
        JOIN parity_value AS stored USING (value_digest)
        WHERE stored.value_kind IS DISTINCT FROM input_value.value_kind
           OR stored.text_value IS DISTINCT FROM input_value.text_value
           OR stored.integer_value IS DISTINCT FROM input_value.integer_value
           OR stored.boolean_value IS DISTINCT FROM input_value.boolean_value
           OR stored.float64_bits IS DISTINCT FROM input_value.float64_bits
           OR stored.blob_sha256 IS DISTINCT FROM
              CASE WHEN input_value.array_dtype IS NULL
                   THEN input_value.blob_sha256 END
           OR stored.reference_id IS DISTINCT FROM input_value.reference_id
    ) THEN
        RAISE EXCEPTION 'typed value digest collision';
    END IF;

    INSERT INTO pg_temp.parity_batch_value_id (local_id, value_id)
    SELECT input_value.local_id, stored.value_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN parity_value AS stored USING (value_digest);

    INSERT INTO parity_value_numeric_array (
        value_id, blob_sha256, array_dtype, array_shape
    )
    SELECT DISTINCT stored.value_id, input_value.blob_sha256,
           input_value.array_dtype, input_value.array_shape
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN parity_value AS stored USING (value_digest)
    WHERE input_value.array_dtype IS NOT NULL
    ON CONFLICT (value_id) DO NOTHING;

    IF EXISTS (
        SELECT 1
        FROM unnest(p_values) AS input_value
        JOIN pg_temp.parity_batch_new_case AS new_case
          ON new_case.case_id = input_value.case_id
        JOIN parity_value AS stored USING (value_digest)
        JOIN parity_value_numeric_array AS array_value
          ON array_value.value_id = stored.value_id
        WHERE input_value.array_dtype IS NOT NULL
          AND (
              array_value.blob_sha256 IS DISTINCT FROM input_value.blob_sha256
              OR array_value.array_dtype IS DISTINCT FROM input_value.array_dtype
              OR array_value.array_shape IS DISTINCT FROM input_value.array_shape
          )
    ) THEN
        RAISE EXCEPTION 'numeric array digest collision';
    END IF;

    INSERT INTO parity_value_child (
        parent_value_id, child_ordinal, object_key, child_value_id
    )
    SELECT parent.value_id, input_child.child_ordinal, input_child.object_key,
           nested.value_id
    FROM unnest(p_value_children) AS input_child
    JOIN pg_temp.parity_batch_value_id AS parent
      ON parent.local_id = input_child.parent_local_id
    JOIN pg_temp.parity_batch_value_id AS nested
      ON nested.local_id = input_child.child_local_id
    ON CONFLICT (parent_value_id, child_ordinal) DO NOTHING;

    IF EXISTS (
        SELECT 1
        FROM unnest(p_value_children) AS input_child
        JOIN pg_temp.parity_batch_value_id AS parent
          ON parent.local_id = input_child.parent_local_id
        JOIN pg_temp.parity_batch_value_id AS nested
          ON nested.local_id = input_child.child_local_id
        JOIN parity_value_child AS stored
          ON stored.parent_value_id = parent.value_id
         AND stored.child_ordinal = input_child.child_ordinal
        WHERE stored.object_key IS DISTINCT FROM input_child.object_key
           OR stored.child_value_id <> nested.value_id
    ) THEN
        RAISE EXCEPTION 'typed value edges conflict with an existing digest';
    END IF;

    INSERT INTO parity_case_root (
        project_id, specification_digest, case_id, value_id
    )
    SELECT p_project_id, p_specification_digest,
           input_value.case_id, mapping.value_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.slot_kind = 'payload';

    INSERT INTO parity_case_dimension (
        project_id, specification_digest, case_id, dimension_name, value_kind,
        text_value, integer_value, boolean_value
    )
    SELECT p_project_id, p_specification_digest, input_row.case_id,
           input_row.dimension_name, input_row.value_kind, input_row.text_value,
           input_row.integer_value, input_row.boolean_value
    FROM unnest(p_dimensions) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_case_requirement (
        project_id, specification_digest, case_id, requirement_id
    )
    SELECT p_project_id, p_specification_digest,
           input_row.case_id, input_row.requirement_id
    FROM unnest(p_requirements) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_case_profile (
        project_id, specification_digest, case_id, profile_id
    )
    SELECT p_project_id, p_specification_digest,
           input_row.case_id, input_row.profile_id
    FROM unnest(p_profiles) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_case_step (
        project_id, specification_digest, case_id, step_ordinal, step_id,
        surface_id, operation_id, receiver_step_id
    )
    SELECT p_project_id, p_specification_digest, input_row.case_id,
           input_row.step_ordinal, input_row.step_id, input_row.surface_id,
           input_row.operation_id, input_row.receiver_step_id
    FROM unnest(p_steps) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_step_argument (
        project_id, specification_digest, case_id, step_ordinal,
        argument_name, value_id
    )
    SELECT p_project_id, p_specification_digest, input_value.case_id,
           input_value.slot_index, input_value.slot_name, mapping.value_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.slot_kind = 'argument';

    INSERT INTO parity_case_observation_selector (
        project_id, specification_digest, case_id, observation_ordinal,
        step_id, field_path
    )
    SELECT p_project_id, p_specification_digest, input_row.case_id,
           input_row.observation_ordinal, input_row.step_id, input_row.field_path
    FROM unnest(p_selectors) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_case_expected_observation (
        project_id, specification_digest, case_id, observation_ordinal,
        step_id, value_id
    )
    SELECT p_project_id, p_specification_digest, input_value.case_id,
           input_value.slot_index, input_value.slot_step_id, mapping.value_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.slot_kind = 'expected';

    INSERT INTO parity_case_asset (
        project_id, specification_digest, case_id, asset_id, asset_kind,
        locator, media_type, expected_sha256, content_sha256
    )
    SELECT p_project_id, p_specification_digest, input_row.case_id,
           input_row.asset_id, input_row.asset_kind, input_row.locator,
           input_row.media_type, input_row.expected_sha256,
           input_row.content_sha256
    FROM unnest(p_assets) AS input_row
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_row.case_id;

    INSERT INTO parity_case_fault_contract (
        project_id, specification_digest, case_id, contract_id,
        injection_point, fault_value_id
    )
    SELECT p_project_id, p_specification_digest, input_value.case_id,
           input_value.fault_contract_id, input_value.fault_injection_point,
           mapping.value_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.slot_kind = 'fault';

    RETURN inserted_count;
END;
$function$;

DROP FUNCTION parity_insert_case_batch(
    TEXT,
    BYTEA,
    parity_input_batch_case[],
    parity_input_batch_dimension[],
    parity_input_batch_requirement[],
    parity_input_batch_profile[],
    parity_input_batch_step[],
    parity_input_batch_selector[],
    parity_input_batch_asset[],
    parity_input_batch_blob[],
    parity_input_batch_value[],
    parity_input_batch_value_child[]
);

CREATE FUNCTION parity_load_case_batch_with_digests(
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
    row_kind TEXT, case_id TEXT, slot_kind TEXT, slot_index INTEGER,
    slot_name TEXT, text0 TEXT, text1 TEXT, text2 TEXT, text3 TEXT,
    integer0 BIGINT, integer1 BIGINT, integer2 BIGINT, integer3 BIGINT,
    boolean0 BOOLEAN, numeric0 NUMERIC, bytes0 BYTEA, bytes1 BYTEA,
    bytes2 BYTEA, integer_array INTEGER[], has_more BOOLEAN
)
LANGUAGE SQL
STABLE
AS $function$
SELECT loaded.row_kind, loaded.case_id, loaded.slot_kind, loaded.slot_index,
       loaded.slot_name, loaded.text0, loaded.text1, loaded.text2,
       CASE WHEN loaded.row_kind = 'value-node'
            THEN encode(value.value_digest, 'hex')
            ELSE loaded.text3 END,
       loaded.integer0, loaded.integer1, loaded.integer2, loaded.integer3,
       loaded.boolean0, loaded.numeric0, loaded.bytes0, loaded.bytes1,
       loaded.bytes2, loaded.integer_array, loaded.has_more
FROM parity_load_case_batch(
    p_project_id, p_specification_digest, p_after_case_id, p_profile_id,
    p_case_ids, p_limit, p_validate_snapshot, p_source_ref,
    p_manifest_digest, p_manifest_schema, p_importer_identity
) AS loaded
LEFT JOIN parity_value AS value
  ON loaded.row_kind = 'value-node'
 AND value.value_id = loaded.integer1
$function$;

CREATE OR REPLACE FUNCTION parity_load_surface_case_batch_kind(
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
    row_kind TEXT, case_id TEXT, slot_kind TEXT, slot_index INTEGER,
    slot_name TEXT, text0 TEXT, text1 TEXT, text2 TEXT, text3 TEXT,
    integer0 BIGINT, integer1 BIGINT, integer2 BIGINT, integer3 BIGINT,
    boolean0 BOOLEAN, numeric0 NUMERIC, bytes0 BYTEA, bytes1 BYTEA,
    bytes2 BYTEA, integer_array INTEGER[], has_more BOOLEAN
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
                  SELECT 1 FROM parity_case_profile AS profile_case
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
    SELECT * FROM parity_load_case_batch_with_digests(
        p_project_id, p_specification_digest, p_after_case_id, p_profile_id,
        COALESCE((SELECT selected.case_ids FROM selected), ARRAY[]::TEXT[]),
        p_limit, p_validate_snapshot, p_source_ref, p_manifest_digest,
        p_manifest_schema, p_importer_identity
    )
)
SELECT loaded.row_kind, loaded.case_id, loaded.slot_kind, loaded.slot_index,
       loaded.slot_name, loaded.text0, loaded.text1, loaded.text2, loaded.text3,
       loaded.integer0, loaded.integer1, loaded.integer2, loaded.integer3,
       loaded.boolean0, loaded.numeric0, loaded.bytes0, loaded.bytes1,
       loaded.bytes2, loaded.integer_array,
       CASE
           WHEN loaded.row_kind <> 'page' THEN loaded.has_more
           WHEN selected.last_case_id IS NULL THEN FALSE
           ELSE EXISTS (
               SELECT 1 FROM parity_case AS later_case
               WHERE later_case.project_id = p_project_id
                 AND later_case.specification_digest = p_specification_digest
                 AND later_case.case_id > selected.last_case_id
                 AND (p_surface_id IS NULL OR later_case.surface_id = p_surface_id)
                 AND (p_verification_kind IS NULL OR later_case.verification_kind = p_verification_kind)
                 AND (p_case_ids IS NULL OR later_case.case_id = ANY(p_case_ids))
                 AND (
                     p_profile_id IS NULL
                     OR EXISTS (
                         SELECT 1 FROM parity_case_profile AS profile_case
                         WHERE profile_case.project_id = later_case.project_id
                           AND profile_case.specification_digest = later_case.specification_digest
                           AND profile_case.case_id = later_case.case_id
                           AND profile_case.profile_id = p_profile_id
                     )
                 )
           )
       END AS has_more
FROM loaded CROSS JOIN selected
$function$;
