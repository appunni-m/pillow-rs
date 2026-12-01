"""ImageStat — statistical analysis of images. Pillow-compatible module."""
from . import _core
from .image import Image, _execution_context_scope


class Stat:
    """Calculate image statistics. Thin wrapper over Rust core stat()."""

    # TODO(pillow-rs#3ptb): preserve `h` (including list-input identity),
    # initialize floor-sized `bands`, and calculate/cache each property only
    # when accessed. Preserve Image.histogram-at-construction, mutations before
    # first access, and per-property faults. Pillow's bands use complete 256-bin
    # chunks, while count/sum/sum2/extrema iterate through the full `h` length;
    # one eager all-statistics call cannot preserve that behavior. Verify
    # callback order and Contrast's lazy `mean` route.
    # VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    def __init__(self, image_or_list, mask=None):
        if isinstance(image_or_list, Image):
            with _execution_context_scope(image_or_list):
                histogram = image_or_list.histogram(mask)
            result = _core.stat_from_histogram(histogram)
            self.count = result['count']
            self.sum = result['sum']
            self.sum2 = result['sum2']
            self.mean = result['mean']
            self.median = result['median']
            self.rms = result['rms']
            self.var = result['var']
            self.stddev = result['stddev']
            self.extrema = result['extrema']
        elif isinstance(image_or_list, list):
            result = _core.stat_from_histogram(list(image_or_list))
            self.count = result['count']
            self.sum = result['sum']
            self.sum2 = result['sum2']
            self.mean = result['mean']
            self.median = result['median']
            self.rms = result['rms']
            self.var = result['var']
            self.stddev = result['stddev']
            self.extrema = result['extrema']
        else:
            # PIL accepts only an Image or a list (not a tuple).
            raise TypeError("first argument must be image or list")
