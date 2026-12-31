//! Shared native-byte vector kernels for the Draw architecture strategies.

mod admission;
mod arithmetic;
mod avx512f;
mod execute;
mod layout;
mod pixel;
mod rasterization;
mod strategy;

use admission::{has_visible_draw_point, has_visible_draw_rectangle, valid_draw_rectangle};
use layout::Avx512FToken;
use layout::DrawLayout;
use pixel::draw_line_source_byte;
pub(crate) use strategy::{avx512f_execute, execute as vector_execute, is_eligible};
