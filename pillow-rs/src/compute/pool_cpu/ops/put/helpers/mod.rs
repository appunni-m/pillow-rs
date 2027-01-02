pub(crate) mod alpha_mask;
pub(crate) mod extract_band;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod extract_band_avx512f;
pub(crate) mod extract_band_strategy;
#[cfg(any(
    target_arch = "x86_64",
    all(
        target_arch = "x86",
        any(target_feature = "sse2", target_feature = "ssse3")
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod extract_band_vector;
pub(crate) mod imaging_core_band;
pub(crate) mod imaging_core_mode;
pub(crate) mod imaging_core_set_mode;
#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod masked_store;
pub(crate) mod put_alpha;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod put_alpha_avx512f;
pub(crate) mod put_alpha_data;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod put_alpha_data_avx512f;
pub(crate) mod put_alpha_data_strategy;
#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod put_alpha_data_vector;
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) mod put_alpha_neon;
pub(crate) mod put_alpha_strategy;
#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod put_alpha_vector;
pub(crate) mod put_data;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod put_data_avx512f;
pub(crate) mod put_data_l16_bytes;
pub(crate) mod put_data_strategy;
pub(crate) mod put_data_value_at;
#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod put_data_vector;
pub(crate) mod put_pixel;
pub(crate) mod put_pixel_strategy;
#[cfg(any(
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
pub(crate) mod put_pixel_vector;
pub(crate) mod scalar_write_support;
pub(crate) mod value_at;
