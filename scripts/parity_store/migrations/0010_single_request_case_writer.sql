-- Keep input-writer row types separate from legacy result tables named
-- parity_batch_*; migration 0014 removes those old output tables.
CREATE TYPE parity_input_batch_case AS (
    case_id TEXT,
    surface_id TEXT,
    operation_id TEXT,
    verification_kind TEXT,
    source_document TEXT,
    source_document_digest BYTEA,
    source_ordinal INTEGER,
    case_digest BYTEA,
    estimated_bytes BIGINT
);

CREATE TYPE parity_input_batch_dimension AS (
    case_id TEXT,
    dimension_name TEXT,
    value_kind TEXT,
    text_value BYTEA,
    integer_value NUMERIC,
    boolean_value BOOLEAN
);

CREATE TYPE parity_input_batch_requirement AS (
    case_id TEXT,
    requirement_id TEXT
);

CREATE TYPE parity_input_batch_profile AS (
    case_id TEXT,
    profile_id TEXT
);

CREATE TYPE parity_input_batch_step AS (
    case_id TEXT,
    step_ordinal INTEGER,
    step_id TEXT,
    surface_id TEXT,
    operation_id TEXT,
    receiver_step_id TEXT
);

CREATE TYPE parity_input_batch_selector AS (
    case_id TEXT,
    observation_ordinal INTEGER,
    step_id TEXT,
    field_path TEXT
);

CREATE TYPE parity_input_batch_asset AS (
    case_id TEXT,
    asset_id TEXT,
    asset_kind TEXT,
    locator TEXT,
    media_type TEXT,
    expected_sha256 BYTEA,
    content_sha256 BYTEA
);

CREATE TYPE parity_input_batch_blob AS (
    sha256 BYTEA,
    raw_length BIGINT,
    compression TEXT,
    payload BYTEA
);

CREATE TYPE parity_input_batch_value AS (
    local_id BIGINT,
    case_id TEXT,
    slot_kind TEXT,
    slot_index INTEGER,
    slot_name TEXT,
    slot_step_id TEXT,
    fault_contract_id TEXT,
    fault_injection_point TEXT,
    value_kind TEXT,
    text_value BYTEA,
    integer_value NUMERIC,
    boolean_value BOOLEAN,
    float64_bits BYTEA,
    blob_sha256 BYTEA,
    reference_id TEXT,
    array_dtype TEXT,
    array_shape INTEGER[]
);

CREATE TYPE parity_input_batch_value_child AS (
    parent_local_id BIGINT,
    child_ordinal INTEGER,
    object_key BYTEA,
    child_local_id BIGINT
);

CREATE FUNCTION parity_insert_case_batch(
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

    CREATE TEMP TABLE IF NOT EXISTS parity_batch_new_case (
        case_id TEXT PRIMARY KEY
    ) ON COMMIT DROP;
    CREATE TEMP TABLE IF NOT EXISTS parity_batch_value_id (
        local_id BIGINT PRIMARY KEY,
        value_id BIGINT NOT NULL UNIQUE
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

    INSERT INTO pg_temp.parity_batch_value_id (local_id, value_id)
    SELECT input_value.local_id,
           nextval(pg_get_serial_sequence('public.parity_value', 'value_id')::regclass)
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_new_case AS new_case
      ON new_case.case_id = input_value.case_id
    ORDER BY input_value.local_id;

    INSERT INTO parity_value (
        value_id, value_kind, text_value, integer_value, boolean_value,
        float64_bits, blob_sha256, reference_id
    ) OVERRIDING SYSTEM VALUE
    SELECT mapping.value_id, input_value.value_kind, input_value.text_value,
           input_value.integer_value, input_value.boolean_value,
           input_value.float64_bits,
           CASE WHEN input_value.array_dtype IS NULL
                THEN input_value.blob_sha256 END,
           input_value.reference_id
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id;

    INSERT INTO parity_value_child (
        parent_value_id, child_ordinal, object_key, child_value_id
    )
    SELECT parent.value_id, input_child.child_ordinal, input_child.object_key,
           nested.value_id
    FROM unnest(p_value_children) AS input_child
    JOIN pg_temp.parity_batch_value_id AS parent
      ON parent.local_id = input_child.parent_local_id
    JOIN pg_temp.parity_batch_value_id AS nested
      ON nested.local_id = input_child.child_local_id;

    INSERT INTO parity_value_numeric_array (
        value_id, blob_sha256, array_dtype, array_shape
    )
    SELECT mapping.value_id, input_value.blob_sha256, input_value.array_dtype,
           input_value.array_shape
    FROM unnest(p_values) AS input_value
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.array_dtype IS NOT NULL;

    INSERT INTO parity_case_root (
        project_id, specification_digest, case_id, value_id
    )
    SELECT p_project_id, p_specification_digest,
           input_value.case_id, mapping.value_id
    FROM unnest(p_values) AS input_value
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
    JOIN pg_temp.parity_batch_value_id AS mapping
      ON mapping.local_id = input_value.local_id
    WHERE input_value.slot_kind = 'fault';

    RETURN inserted_count;
END;
$function$;
