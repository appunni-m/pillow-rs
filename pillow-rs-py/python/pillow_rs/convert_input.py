"""Resolve host-defined Convert mode callbacks at the Python boundary."""


class PyCMSError(Exception):
    """Report an invalid host mode passed to a Pillow-compatible CMS transform."""

    __module__ = "PIL.ImageCms"


def resolve_custom_mode(source, mode, matrix, palette):
    """Return a copy decision or a canonical route after host comparisons."""
    if not mode and source == "P":
        return False, None, matrix, palette, False
    if not mode:
        return True, None, None, palette, False
    if mode == source and not matrix:
        return True, None, None, palette, False
    if matrix:
        if mode not in ("L", "RGB"):
            raise ValueError("illegal conversion")
        if isinstance(mode, str):
            return False, str.__str__(mode), matrix, palette, False
        raise TypeError(f"argument 1 must be str, not {type(mode).__name__}")
    if source == "RGBA":
        if mode == "P":
            return False, "P", None, palette, False
        if mode == "PA":
            return False, "PA", None, palette, False
    from .enums import Palette

    if mode == "P" and palette == Palette.ADAPTIVE:
        return False, "P", None, Palette.ADAPTIVE, False
    if source == "LAB" or mode == "LAB":
        if mode == "LAB":
            if source == "La":
                raise ValueError("conversion from La to L not supported")
            cms = True
        else:
            cms = mode in ("RGB", "RGBA", "RGBX")
        if cms and isinstance(mode, str):
            return False, str.__str__(mode), None, palette, "cms"
        if cms:
            error = TypeError(
                f"buildTransform() argument 4 must be str, not {type(mode).__name__}"
            )
            raise PyCMSError(error) from error
    if isinstance(mode, str):
        # Native argument parsing reads the string payload after Python has
        # performed the subclass's comparisons.
        return False, str.__str__(mode), matrix, palette, True
    raise TypeError(f"argument 1 must be str, not {type(mode).__name__}")
