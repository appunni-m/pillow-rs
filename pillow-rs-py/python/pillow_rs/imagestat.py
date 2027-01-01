"""Image statistics with Rust-owned arithmetic and Pillow's lazy attributes."""

from functools import cached_property

from . import _core
from .image import Image, _execution_context_scope


class Stat:
    """Calculate image statistics from an image or a precomputed histogram."""

    # TODO(pillow-rs#3ptb): parity-check integer boundaries, subclass callbacks,
    # list identity/mutation/cache order, partial-band faults, and Contrast's
    # lazy `mean` route.
    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat.stat.standard
    def __init__(self, image_or_list, mask=None):
        if isinstance(image_or_list, Image):
            with _execution_context_scope(image_or_list):
                self.h = image_or_list.histogram(mask)
        elif isinstance(image_or_list, list):
            self.h = image_or_list
        else:
            raise TypeError("first argument must be image or list")
        self.bands = list(range(len(self.h) // 256))

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.count.standard
    @cached_property
    def count(self):
        return _core.stat_histogram_property(self.h, self.bands, "count")

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.sum.standard
    @cached_property
    def sum(self):
        return _core.stat_histogram_property(self.h, self.bands, "sum")

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.sum2.standard
    @cached_property
    def sum2(self):
        return _core.stat_histogram_property(self.h, self.bands, "sum2")

    # VERIFY: source=reviewed@2027-01-02/stat-band-iteration; parity=pending; benchmark=pending
    @cached_property
    def mean(self):
        if type(self.bands) is not list or not self.bands:
            return _core.stat_dynamic_property(self, "mean")
        count = self.count
        sum_values = self.sum if any(count[band] for band in self.bands) else []
        return _core.stat_histogram_property(
            None, self.bands, "mean", sum=sum_values, count=count
        )

    # VERIFY: source=reviewed@2027-01-02/stat-band-iteration; parity=pending; benchmark=pending
    @cached_property
    def median(self):
        if type(self.bands) is not list or not self.bands:
            return _core.stat_dynamic_property(self, "median")
        return _core.stat_histogram_property(
            self.h, self.bands, "median", count=self.count
        )

    # VERIFY: source=reviewed@2027-01-02/stat-band-iteration; parity=pending; benchmark=pending
    @cached_property
    def rms(self):
        if type(self.bands) is not list or not self.bands:
            return _core.stat_dynamic_property(self, "rms")
        count = self.count
        sum2 = self.sum2 if any(count[band] for band in self.bands) else []
        return _core.stat_histogram_property(
            None, self.bands, "rms", sum2=sum2, count=count
        )

    # VERIFY: source=reviewed@2027-01-02/stat-band-iteration; parity=pending; benchmark=pending
    @cached_property
    def var(self):
        if type(self.bands) is not list or not self.bands:
            return _core.stat_dynamic_property(self, "var")
        count = self.count
        if any(count[band] for band in self.bands):
            sum2 = self.sum2
            sum_values = self.sum
        else:
            sum2 = []
            sum_values = []
        return _core.stat_histogram_property(
            None,
            self.bands,
            "var",
            sum=sum_values,
            sum2=sum2,
            count=count,
        )

    # VERIFY: source=reviewed@2027-01-02/stat-band-iteration; parity=pending; benchmark=pending
    @cached_property
    def stddev(self):
        if type(self.bands) is not list or not self.bands:
            return _core.stat_dynamic_property(self, "stddev")
        return _core.stat_histogram_property(
            None, self.bands, "stddev", variance=self.var
        )

    # VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.extrema.standard
    @cached_property
    def extrema(self):
        return _core.stat_histogram_property(self.h, self.bands, "extrema")


Global = Stat
