"""Validate observed CPU selections against the Rust-owned strategy declarations."""

from functools import lru_cache


# VERIFY: source=reviewed@2027-01-01/receipt-declarations; parity=pending; benchmark=n/a
@lru_cache(maxsize=None)
def declared_strategies(core, operation: str, mode: str, requested: str) -> tuple:
    """Cache the available declarations for one native build and selector."""
    return tuple(core._migration_cpu_strategy_declarations(operation, mode, requested))


# VERIFY: source=reviewed@2027-01-02/injected-architecture; parity=pending; benchmark=n/a
def validate_cpu_strategy_receipts(receipts: list[dict], core, requested: str) -> None:
    """Reject undeclared, unavailable, or incorrectly reported CPU selections."""
    reasons = {"missing_specialization", "unavailable_build", "unavailable_hardware",
               "ineligible_request"}
    for receipt in receipts:
        for operation in receipt.get("operation_telemetry") or ():
            selections = operation.get("strategy_selections")
            if selections is None:
                raise RuntimeError("CPU operation omitted strategy selection evidence")
            if operation.get("selected_architecture") and not selections:
                raise RuntimeError("CPU operation omitted its selected strategy")
            if (selections and operation.get("selected_architecture") is not None
                    and operation["selected_architecture"] != selections[-1]["architecture"]):
                raise RuntimeError("CPU operation reported an inconsistent final selection")
            for selection in selections:
                name, mode, selected = (selection["operation"], selection["mode"],
                                        selection["architecture"])
                if selection.get("requested_architecture") != requested:
                    raise RuntimeError(
                        f"{name}/{mode} received {selection.get('requested_architecture')}, "
                        f"expected injected {requested}"
                    )
                declarations = declared_strategies(core, name, mode, requested)
                available = {arch for arch, _ in declarations}
                exact_unconditional = requested != "default" and any(
                    arch == requested and unconditional for arch, unconditional in declarations
                )
                fallback = selection.get("fallback")
                if selected not in available:
                    raise RuntimeError(f"{name}/{mode} selected undeclared or unavailable {selected}")
                if exact_unconditional and selected != requested:
                    raise RuntimeError(f"{name}/{mode} skipped available {requested}")
                if fallback is not None and fallback not in reasons:
                    raise RuntimeError(f"{name}/{mode} reported unknown fallback {fallback}")
                if selected == requested and fallback is not None:
                    raise RuntimeError(f"{name}/{mode} selected {selected} with a fallback")
                if requested != "default" and selected != requested and fallback is None:
                    raise RuntimeError(f"{name}/{mode} omitted its fallback reason")


# VERIFY: source=reviewed@2027-01-02/injected-architecture-contract; parity=pending; benchmark=n/a
def verify_requested_architecture_contract(receipt: dict, core, requested: str) -> None:
    """Check that a live selection cannot be accepted without its injected context."""
    selection = next(
        (selection for operation in receipt.get("operation_telemetry", ())
         for selection in operation.get("strategy_selections", ())), None,
    )
    if selection is None:
        raise RuntimeError("CPU context contract requires a live strategy selection")
    for replacement in (None, "default" if requested != "default" else "neon"):
        changed = dict(selection)
        if replacement is None:
            changed.pop("requested_architecture", None)
        else:
            changed["requested_architecture"] = replacement
        altered = {"operation_telemetry": [{"strategy_selections": [changed]}]}
        try:
            validate_cpu_strategy_receipts([altered], core, requested)
        except RuntimeError as error:
            if "expected injected" not in str(error):
                raise
        else:
            raise RuntimeError("CPU context contract accepted an altered selection")


# VERIFY: source=reviewed@2027-01-02/receipt-schema; parity=pending; benchmark=n/a
def verify_strategy_receipt_schema(receipt: dict) -> None:
    """Validate a live receipt through the benchmark aggregator and result schema."""
    from copy import deepcopy
    from scripts.run_migration_benchmark import execution_result
    from scripts.validate_migration_parity_result import execution_receipt

    record = {**receipt, "status": "completed", "terminal_complete": True, "step_id": "probe"}
    result = execution_result("target_profile", "python-cpu", [record], {"boundary": "whole_workflow"})
    execution_receipt(result, "native CPU probe")
    for replacement in (None, "unknown-architecture"):
        altered = deepcopy(result)
        selection = next(s for op in altered["operation_telemetry"]
                         for s in op["strategy_selections"])
        if replacement is None:
            selection.pop("requested_architecture")
        else:
            selection["requested_architecture"] = replacement
        try:
            execution_receipt(altered, "altered CPU probe")
        except ValueError:
            continue
        raise RuntimeError("CPU receipt schema accepted an invalid requested architecture")


class AuditedCpuReceipts:
    """Validate each focused probe's telemetry as it is drained."""

    def __init__(self, core, requested: str):
        self.core = core
        self.requested = requested

    def take_pipeline_telemetry(self):
        receipt = self.core.take_pipeline_telemetry()
        if receipt:
            validate_cpu_strategy_receipts([receipt], self.core, self.requested)
        return receipt

    # VERIFY: source=reviewed@2027-01-01/receipt-availability; parity=pending; benchmark=n/a
    def has_declared_architecture(self, operation: str, mode: str) -> bool:
        """Return whether the requested strategy is available on this build and host."""
        return any(architecture == self.requested for architecture, _ in
                   declared_strategies(self.core, operation, mode, self.requested))
