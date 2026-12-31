//! Exact-mode operation families for serial CPU execution.
// TODO(pillow-rs#3ptb): complete the Stage 5 source audit tracked in
// docs/CPU_REFACTOR_PLAN.md and docs/CPU_REFACTOR_INVENTORY.md.
// Reconcile each direct-instruction leaf's ISA, mode support declaration,
// request guard, and prepared caller before entering the validation stages.
// Remaining DynamicImage operands in Default/architecture adapters are
// declared multi-image boundaries: Chops secondary operands, Composite's
// source/destination/mask tuple, and Draw's mask or shared result envelope.
// Their mode relationships are checked before pixel loops; they are not
// same-mode kernels guessing a mode from their primary samples.

pub(crate) mod analysis;
pub(crate) mod chops;
pub(crate) mod color;
pub(crate) mod color3dlut;
pub(crate) mod composite;
pub(crate) mod crop;
pub(crate) mod draw;
pub(crate) mod effects;
pub(crate) mod enhance;
pub(crate) mod eval;
pub(crate) mod filter;
pub(crate) mod geometry;
pub(crate) mod grayscale;
pub(crate) mod imageops;
pub(crate) mod paste;
pub(crate) mod put;
pub(crate) mod reduce;
pub(crate) mod resize;
pub(crate) mod rotate;
pub(crate) mod thumbnail;
pub(crate) mod transform;
pub(crate) mod transpose;
