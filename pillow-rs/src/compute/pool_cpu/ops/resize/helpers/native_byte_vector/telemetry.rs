// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(super) fn record_vector_work(
    horizontal_blocks: u64,
    vertical_blocks: u64,
    horizontal_tail: u64,
    vertical_tail: u64,
) {
    // Positive block counts promote this scalar-control default to `vector`.
    // Keep all-skipped/sparse paths from claiming vector execution.
    crate::compute::record_pipeline_operation_path("scalar-control");
    crate::compute::record_pipeline_operation_vector_blocks(
        horizontal_blocks.saturating_add(vertical_blocks),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        horizontal_tail.saturating_add(vertical_tail),
    );
}
