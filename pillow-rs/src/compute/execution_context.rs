//! Immutable backend and CPU architecture selection for image execution.

use super::Backend;
#[cfg(feature = "test-api")]
use std::cell::Cell;
use std::sync::OnceLock;

/// CPU implementation architecture selected for one routed operation or pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Architecture {
    /// Portable scalar fallback and default CPU request policy.
    ///
    /// A Default request may select a declared build-target baseline strategy;
    /// the selected implementation identity records that strategy explicitly.
    Default,
    /// AArch64 baseline implementation for target-specific serial arithmetic.
    Aarch64,
    /// x86_64 baseline implementation without optional instruction requirements.
    X86_64,
    /// 32-bit x86 baseline implementation without optional instruction requirements.
    X86,
    /// WebAssembly baseline implementation without SIMD128 requirements.
    Wasm32,
    /// AArch64 NEON implementation.
    Neon,
    /// x86 SSE2 implementation.
    Sse2,
    /// x86 SSE3 implementation.
    Sse3,
    /// x86 SSSE3 implementation.
    Ssse3,
    /// x86 AVX implementation.
    Avx,
    /// x86 AVX2 implementation.
    Avx2,
    /// x86 AVX implementation with FMA3 available.
    AvxFma,
    /// x86 AVX2 implementation with FMA3 available.
    Avx2Fma,
    /// x86 AVX-512 Foundation implementation.
    Avx512F,
    /// WebAssembly's statically enabled 128-bit SIMD implementation.
    WasmSimd128,
}

impl Architecture {
    /// Every CPU architecture policy and concrete implementation identity.
    pub const ALL: [Self; 15] = [
        Self::Default,
        Self::Aarch64,
        Self::X86_64,
        Self::X86,
        Self::Wasm32,
        Self::Neon,
        Self::Sse2,
        Self::Sse3,
        Self::Ssse3,
        Self::Avx,
        Self::Avx2,
        Self::AvxFma,
        Self::Avx2Fma,
        Self::Avx512F,
        Self::WasmSimd128,
    ];

    /// Returns the architecture policy selected once for this process.
    ///
    /// Host capabilities are captured once and reused by strategy admission.
    /// The prepared selection carries that snapshot into safe target-feature
    /// entries, so kernels do not probe the hardware again.
    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    #[must_use]
    pub fn detected_host() -> Self {
        CpuCapabilities::host().preferred()
    }

    /// Returns the directory name for the architecture-specific implementation.
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    #[must_use]
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Aarch64 => "aarch64",
            Self::X86_64 => "x86_64",
            Self::X86 => "x86",
            Self::Wasm32 => "wasm32",
            Self::Neon => "neon",
            Self::Sse2 => "sse2",
            Self::Sse3 => "sse3",
            Self::Ssse3 => "ssse3",
            Self::Avx | Self::AvxFma => "avx",
            Self::Avx2 | Self::Avx2Fma => "avx2",
            Self::Avx512F => "avx512f",
            Self::WasmSimd128 => "wasm_simd128",
        }
    }

    /// Returns a stable diagnostic name for the selected CPU architecture.
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Aarch64 => "aarch64",
            Self::X86_64 => "x86_64",
            Self::X86 => "x86",
            Self::Wasm32 => "wasm32",
            Self::Neon => "neon",
            Self::Sse2 => "sse2",
            Self::Sse3 => "sse3",
            Self::Ssse3 => "ssse3",
            Self::Avx => "avx",
            Self::Avx2 => "avx2",
            Self::AvxFma => "avx_fma",
            Self::Avx2Fma => "avx2_fma",
            Self::Avx512F => "avx512f",
            Self::WasmSimd128 => "wasm_simd128",
        }
    }

    /// Whether this selected architecture includes FMA3.
    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    #[must_use]
    pub const fn has_fma(self) -> bool {
        matches!(self, Self::AvxFma | Self::Avx2Fma)
    }
}

#[cfg(feature = "test-api")]
std::thread_local! {
    static TEST_ARCHITECTURE: Cell<Option<Architecture>> = const { Cell::new(None) };
}

#[cfg(feature = "test-api")]
pub(super) fn set_test_architecture(architecture: Architecture) {
    TEST_ARCHITECTURE.set(Some(architecture));
}

#[cfg(feature = "test-api")]
fn test_architecture() -> Option<Architecture> {
    TEST_ARCHITECTURE.get()
}

#[cfg(not(feature = "test-api"))]
const fn test_architecture() -> Option<Architecture> {
    None
}

/// Independently detected capabilities, kept at the context boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CpuCapabilities {
    neon: bool,
    sse2: bool,
    sse3: bool,
    ssse3: bool,
    avx: bool,
    avx2: bool,
    avx512f: bool,
    fma: bool,
    wasm_simd128: bool,
    wasm32: bool,
}

impl CpuCapabilities {
    const PORTABLE: Self = Self {
        neon: false,
        sse2: false,
        sse3: false,
        ssse3: false,
        avx: false,
        avx2: false,
        avx512f: false,
        fma: false,
        wasm_simd128: false,
        wasm32: false,
    };

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn host() -> Self {
        static HOST: OnceLock<CpuCapabilities> = OnceLock::new();
        *HOST.get_or_init(Self::detect)
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    const fn supports(self, architecture: Architecture) -> bool {
        match architecture {
            Architecture::Default => true,
            Architecture::Aarch64 => cfg!(target_arch = "aarch64"),
            Architecture::X86_64 => cfg!(target_arch = "x86_64"),
            Architecture::X86 => cfg!(target_arch = "x86"),
            Architecture::Wasm32 => cfg!(target_arch = "wasm32"),
            Architecture::Neon => self.neon,
            Architecture::Sse2 => self.sse2,
            Architecture::Sse3 => self.sse3,
            Architecture::Ssse3 => self.ssse3,
            Architecture::Avx => self.avx,
            Architecture::Avx2 => self.avx2,
            Architecture::AvxFma => self.avx && self.fma,
            Architecture::Avx2Fma => self.avx2 && self.fma,
            Architecture::Avx512F => self.avx512f,
            Architecture::WasmSimd128 => self.wasm_simd128,
        }
    }

    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    fn preferred(self) -> Architecture {
        if self.avx512f {
            Architecture::Avx512F
        } else if self.avx2 {
            if self.fma {
                Architecture::Avx2Fma
            } else {
                Architecture::Avx2
            }
        } else if self.avx {
            if self.fma {
                Architecture::AvxFma
            } else {
                Architecture::Avx
            }
        } else if self.ssse3 {
            Architecture::Ssse3
        } else if self.sse3 {
            Architecture::Sse3
        } else if self.sse2 {
            Architecture::Sse2
        } else if self.neon {
            Architecture::Neon
        } else if self.wasm_simd128 {
            Architecture::WasmSimd128
        } else if self.wasm32 {
            Architecture::Wasm32
        } else {
            Architecture::Default
        }
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn detect() -> Self {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        {
            return Self {
                sse2: std::is_x86_feature_detected!("sse2"),
                sse3: std::is_x86_feature_detected!("sse3"),
                ssse3: std::is_x86_feature_detected!("ssse3"),
                avx: std::is_x86_feature_detected!("avx"),
                avx2: std::is_x86_feature_detected!("avx2"),
                avx512f: std::is_x86_feature_detected!("avx512f"),
                fma: std::is_x86_feature_detected!("fma"),
                ..Self::PORTABLE
            };
        }
        #[cfg(target_arch = "aarch64")]
        {
            Self {
                neon: cfg!(target_feature = "neon"),
                ..Self::PORTABLE
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self {
                wasm_simd128: cfg!(target_feature = "simd128"),
                wasm32: true,
                ..Self::PORTABLE
            }
        }
        #[cfg(not(any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "aarch64",
            target_arch = "wasm32"
        )))]
        {
            Self::PORTABLE
        }
    }
}

/// Backend and CPU architecture selected at the pipeline or eager-operation boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExecutionContext {
    backend: Backend,
    architecture: Architecture,
    capabilities: CpuCapabilities,
}

/// Requested backend and resolved CPU execution context for one operation.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CpuExecutionRoute {
    requested_backend: Option<Backend>,
    pinned_backend: Option<Backend>,
    context: ExecutionContext,
}

impl CpuExecutionRoute {
    /// Combines the public backend request with its resolved CPU context.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub const fn new(requested_backend: Option<Backend>, context: ExecutionContext) -> Self {
        Self {
            requested_backend,
            pinned_backend: None,
            context,
        }
    }

    /// Applies an existing image pin while retaining the original request for
    /// fallback reporting and operation receipts.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub const fn with_pinned_backend(mut self, pinned_backend: Option<Backend>) -> Self {
        self.pinned_backend = pinned_backend;
        self
    }

    /// Returns the backend request whose fallback must remain observable.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub const fn requested_backend(self) -> Option<Backend> {
        self.requested_backend
    }

    /// Returns the explicit image pin, if the caller supplied one.
    // VERIFY: source=reviewed@2027-01-02/blend-eager-boundary; parity=pending; benchmark=pending
    pub const fn pinned_backend(self) -> Option<Backend> {
        self.pinned_backend
    }

    /// Returns the already selected execution context.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub const fn context(self) -> ExecutionContext {
        self.context
    }

    /// Selects the existing image pin, then the request, then the resolved backend.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    pub const fn child_backend(self) -> Backend {
        match self.pinned_backend {
            Some(backend) => backend,
            None => match self.requested_backend {
                Some(backend) => backend,
                None => self.context.backend(),
            },
        }
    }
}

impl ExecutionContext {
    /// Resolves the existing public routing choice once at an execution boundary.
    ///
    /// Compatibility SIMD denotes CPU execution with the centrally selected host
    /// architecture. Ordinary CPU injects serial Default policy; an operation may
    /// still select its declared target-baseline strategy without changing that
    /// requested policy.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn for_routed_backend(backend: Backend) -> Self {
        let requested_architecture = test_architecture();
        let (backend, architecture) = match backend {
            Backend::Cpu => (
                Backend::Cpu,
                requested_architecture.unwrap_or(Architecture::Default),
            ),
            Backend::Simd => (
                Backend::Cpu,
                requested_architecture.unwrap_or_else(Architecture::detected_host),
            ),
            Backend::Gpu => (Backend::Gpu, Architecture::Default),
        };
        Self::new(backend, architecture)
    }

    /// Uses the injected CPU policy for fallback work, or resolves CPU routing.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn for_cpu_fallback(injected: Option<Self>) -> Self {
        injected
            .filter(|context| context.backend() == Backend::Cpu)
            .unwrap_or_else(|| Self::for_routed_backend(Backend::Cpu))
    }

    /// Captures routing policy and the host capabilities detected once.
    ///
    /// Strategy admission checks [`Self::supports_architecture`] before optional
    /// instructions execute. An unavailable requested architecture is retained
    /// so the prepared plan can explain its explicit Default fallback. The
    /// compatibility `Backend::Simd` alias is stored as `Backend::Cpu`; the
    /// explicitly supplied architecture remains unchanged.
    // TODO(pillow-rs#3ptb): add a Rust-only parity route that constructs this
    // context directly and verifies the selected/fallback architecture receipt.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[must_use]
    pub fn new(backend: Backend, architecture: Architecture) -> Self {
        Self {
            backend: match backend {
                Backend::Simd => Backend::Cpu,
                backend => backend,
            },
            architecture,
            capabilities: CpuCapabilities::host(),
        }
    }

    /// Returns the selected execution backend.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    #[must_use]
    pub const fn backend(self) -> Backend {
        self.backend
    }

    /// Returns the selected CPU architecture.
    // VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    #[must_use]
    pub const fn architecture(self) -> Architecture {
        self.architecture
    }

    /// Whether a concrete implementation belongs to the injected architecture policy.
    ///
    /// Required instruction sets are checked independently after this policy
    /// relation; AVX2 alone does not establish SSSE3 or FMA availability.
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    #[must_use]
    pub const fn permits_architecture(self, implementation: Architecture) -> bool {
        // A missing or unavailable specialization may use the same build-target
        // baseline that a Default request would select.
        if matches!(implementation, Architecture::Aarch64) && cfg!(target_arch = "aarch64")
            || matches!(implementation, Architecture::X86_64) && cfg!(target_arch = "x86_64")
            || matches!(implementation, Architecture::X86) && cfg!(target_arch = "x86")
            || matches!(implementation, Architecture::Wasm32) && cfg!(target_arch = "wasm32")
        {
            return true;
        }
        match self.architecture {
            Architecture::Default => match implementation {
                Architecture::Default => true,
                Architecture::Aarch64 => cfg!(target_arch = "aarch64"),
                Architecture::X86_64 => cfg!(target_arch = "x86_64"),
                Architecture::X86 => cfg!(target_arch = "x86"),
                Architecture::Wasm32 => cfg!(target_arch = "wasm32"),
                _ => false,
            },
            Architecture::Aarch64 => {
                matches!(
                    implementation,
                    Architecture::Default | Architecture::Aarch64
                )
            }
            Architecture::X86_64 => {
                matches!(implementation, Architecture::Default | Architecture::X86_64)
            }
            Architecture::X86 => {
                matches!(implementation, Architecture::Default | Architecture::X86)
            }
            Architecture::Neon => {
                matches!(
                    implementation,
                    Architecture::Default | Architecture::Aarch64 | Architecture::Neon
                )
            }
            Architecture::WasmSimd128 => matches!(
                implementation,
                Architecture::Default | Architecture::Wasm32 | Architecture::WasmSimd128
            ),
            Architecture::Wasm32 => {
                matches!(implementation, Architecture::Default | Architecture::Wasm32)
            }
            Architecture::Sse2
            | Architecture::Sse3
            | Architecture::Ssse3
            | Architecture::Avx
            | Architecture::AvxFma
            | Architecture::Avx2
            | Architecture::Avx2Fma
            | Architecture::Avx512F => permits_x86_architecture(self.architecture, implementation),
        }
    }

    /// Whether the captured host supports the exact required instructions.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    #[must_use]
    pub const fn supports_architecture(self, architecture: Architecture) -> bool {
        self.capabilities.supports(architecture)
    }

    /// Reads one host capability from the process-wide detection snapshot.
    /// Safe architecture adapters use this only as a target-feature entry
    /// guard; strategy choice remains in the injected context.
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    pub(crate) fn host_supports_architecture(architecture: Architecture) -> bool {
        CpuCapabilities::host().supports(architecture)
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
const fn permits_x86_architecture(policy: Architecture, implementation: Architecture) -> bool {
    match policy {
        Architecture::Sse2 => matches!(
            implementation,
            Architecture::Default | Architecture::X86 | Architecture::X86_64 | Architecture::Sse2
        ),
        Architecture::Sse3 => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
        ),
        Architecture::Ssse3 => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
        ),
        Architecture::Avx => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
                | Architecture::Avx
        ),
        Architecture::AvxFma => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
                | Architecture::Avx
                | Architecture::AvxFma
        ),
        Architecture::Avx2 => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
                | Architecture::Avx
                | Architecture::Avx2
        ),
        Architecture::Avx2Fma => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
                | Architecture::Avx
                | Architecture::AvxFma
                | Architecture::Avx2
                | Architecture::Avx2Fma
        ),
        Architecture::Avx512F => matches!(
            implementation,
            Architecture::Default
                | Architecture::X86
                | Architecture::X86_64
                | Architecture::Sse2
                | Architecture::Sse3
                | Architecture::Ssse3
                | Architecture::Avx
                | Architecture::AvxFma
                | Architecture::Avx2
                | Architecture::Avx2Fma
                | Architecture::Avx512F
        ),
        Architecture::Default
        | Architecture::Aarch64
        | Architecture::X86_64
        | Architecture::X86
        | Architecture::Neon
        | Architecture::WasmSimd128
        | Architecture::Wasm32 => false,
    }
}
