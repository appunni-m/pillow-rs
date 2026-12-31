#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
pub(crate) mod extract_band_impl;
pub(crate) mod put_alpha_data_impl;
pub(crate) mod put_alpha_impl;
pub(crate) mod put_data_impl;
pub(crate) mod put_pixel_impl;
