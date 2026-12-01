"""Image statistics with Rust-owned arithmetic and Pillow's lazy attributes."""

from functools import cached_property

from . import _core
from .image import Image, _execution_context_scope


class Stat:
    """Calculate image statistics from an image or a precomputed histogram."""

    # TODO(pillow-rs#3ptb): verify list identity, mutation/cache ordering,
    # partial-band faults, and Contrast's lazy `mean` route in frozen parity.
    # VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    def __init__(self, image_or_list, mask=None):
        if isinstance(image_or_list, Image):
            with _execution_context_scope(image_or_list):
                self.h = image_or_list.histogram(mask)
        elif isinstance(image_or_list, list):
            self.h = image_or_list
        else:
            raise TypeError("first argument must be image or list")
        self.bands = list(range(len(self.h) // 256))

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1a1c13c76ca74; benchmark=pending
    @cached_property
    def count(self):
        return _core.stat_histogram_property(self.h, self.bands, "count")

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1a1c13c76ca74; benchmark=pending
    @cached_property
    def sum(self):
        return _core.stat_histogram_property(self.h, self.bands, "sum")

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def sum2(self):
        return _core.stat_histogram_property(self.h, self.bands, "sum2")

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def mean(self):
        count = self.count
        sum_values = self.sum if any(count[band] for band in self.bands) else []
        return _core.stat_histogram_property(
            self.h, self.bands, "mean", sum=sum_values, count=count
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def median(self):
        return _core.stat_histogram_property(
            self.h, self.bands, "median", count=self.count
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def rms(self):
        count = self.count
        sum2 = self.sum2 if any(count[band] for band in self.bands) else []
        return _core.stat_histogram_property(
            self.h, self.bands, "rms", sum2=sum2, count=count
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def var(self):
        count = self.count
        if any(count[band] for band in self.bands):
            sum2 = self.sum2
            sum_values = self.sum
        else:
            sum2 = []
            sum_values = []
        return _core.stat_histogram_property(
            self.h,
            self.bands,
            "var",
            sum=sum_values,
            sum2=sum2,
            count=count,
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def stddev(self):
        return _core.stat_histogram_property(
            self.h, self.bands, "stddev", variance=self.var
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-a65b043008f34ba993f1c13c76ca74; benchmark=pending
    @cached_property
    def extrema(self):
        return _core.stat_histogram_property(self.h, self.bands, "extrema")


Global = Stat
