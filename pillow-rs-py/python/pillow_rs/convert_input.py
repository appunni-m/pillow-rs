"""Resolve host-defined Convert mode callbacks at the Python boundary."""


class PyCMSError(Exception):
    """Report an invalid host mode passed to a Pillow-compatible CMS transform."""

    __module__ = "PIL.ImageCms"


def resolve_custom_mode(source, mode, matrix, palette):
    """Return a copy decision or a canonical route after host comparisons."""
    if not mode and source == "P":
        return False, None, matrix, palette, False, None
    if not mode:
        return True, None, None, palette, False, None
    first = None
    if mode == source:
        first = bool(matrix)
        if not first:
            return True, None, None, palette, False, None
    second = bool(matrix)
    truthiness = (second, second) if first is None else (first, second)
    if second:
        if mode not in ("L", "RGB"):
            raise ValueError("illegal conversion")
        if isinstance(mode, str):
            return False, str.__str__(mode), matrix, palette, False, truthiness
        raise TypeError(f"argument 1 must be str, not {type(mode).__name__}")
    if source == "RGBA":
        if mode == "P":
            return False, "P", None, palette, False, None
        if mode == "PA":
            return False, "PA", None, palette, False, None
    from .enums import Palette

    if mode == "P" and palette == Palette.ADAPTIVE:
        return False, "P", None, Palette.ADAPTIVE, False, None
    if source == "LAB" or mode == "LAB":
        normalize = mode == "LAB"
        if normalize:
            if source == "La":
                raise ValueError("conversion from La to L not supported")
            cms = True
        else:
            cms = mode in ("RGB", "RGBA", "RGBX")
        if cms and isinstance(mode, str):
            value = str.__str__(mode)
            expected = ("LAB",) if normalize or source != "LAB" else ("RGB", "RGBA", "RGBX")
            if value not in expected:
                raise PyCMSError("cannot build transform")
            route = "normalize_cms" if normalize and source == "LAB" else "cms"
            return False, value, None, palette, route, None
        if cms:
            error = TypeError(
                f"buildTransform() argument 4 must be str, not {type(mode).__name__}"
            )
            raise PyCMSError(error) from error
    if isinstance(mode, str):
        return False, str.__str__(mode), matrix, palette, "ordinary", truthiness
    raise TypeError(f"argument 1 must be str, not {type(mode).__name__}")
