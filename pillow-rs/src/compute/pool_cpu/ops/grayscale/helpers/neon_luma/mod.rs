//! Native grayscale support for this architecture.

mod grayscale;
pub(crate) use grayscale::luma;
pub(crate) use grayscale::{execute, execute_la};
