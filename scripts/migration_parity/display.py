"""Safe, input-driven display helpers for migration parity workflows."""

from __future__ import annotations

from contextlib import contextmanager
import errno
import io
import os
from typing import Any, Callable, Iterator


CAPTURE_VIEWER_PROTOCOL = "capture-viewer"
PLATFORM_VIEWER_PROTOCOL = "capture-platform-viewer"
CAPTURE_VIEWER_FIELDS = {
    "protocol",
    "viewer_id",
    "image_step_id",
    "format",
    "accept",
    "registration",
    "hook",
}
PLATFORM_VIEWER_FIELDS = {
    "protocol",
    "viewer_id",
    "image_step_id",
    "viewer_class",
    "launch_failure",
}
PLATFORM_VIEWER_CLASSES = {
    "WindowsViewer",
    "MacViewer",
    "XDGViewer",
    "DisplayViewer",
    "GmDisplayViewer",
    "EogViewer",
    "XVViewer",
}
DISPLAY_PROTOCOLS = {CAPTURE_VIEWER_PROTOCOL, PLATFORM_VIEWER_PROTOCOL}

_DISPLAY_SURFACE_PREFIX = "PIL.ImageShow"
_DISPLAY_IMAGE_OPERATION = ("PIL.Image.Image", "show")


def _memory_display_bytes(
    image: Any, format_name: str | None, options: dict[str, Any]
) -> bytes:
    """Encode a viewer image into memory without creating a display file."""

    stream = io.BytesIO()
    if format_name in (None, "PPM"):
        if image.mode == "1":
            image = image.convert("L")
        elif image.mode in ("P", "RGBA") or image.mode not in ("L", "RGB"):
            image = image.convert("RGB")
        width, height = image.size
        if image.mode == "L":
            header = f"P5\n{width} {height}\n255\n".encode("ascii")
        elif image.mode == "RGB":
            header = f"P6\n{width} {height}\n255\n".encode("ascii")
        else:
            raise ValueError(f"unsupported PPM display mode: {image.mode}")
        stream.write(header)
        stream.write(image.tobytes())
    else:
        image.save(stream, format_name, **options)
    return stream.getvalue()


def _memory_path_and_content(
    value: Any, files: dict[str, bytes]
) -> tuple[str, bytes | None]:
    """Resolve a virtual display path or file object without disk access."""

    getvalue = getattr(value, "getvalue", None)
    name = str(getattr(value, "name", value))
    if callable(getvalue):
        content = getvalue()
        if not isinstance(content, bytes):
            raise TypeError("display memory file did not contain bytes")
        files[name] = content
        return name, content
    return name, files.get(name)


def _capture_viewer_spec(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict) or set(value) != CAPTURE_VIEWER_FIELDS:
        raise ValueError("capture-viewer has an invalid field set")
    if value.get("protocol") != CAPTURE_VIEWER_PROTOCOL:
        raise ValueError("unsupported display helper protocol")
    if not isinstance(value["viewer_id"], str) or not value["viewer_id"]:
        raise ValueError("capture-viewer viewer_id must be a non-empty string")
    if not isinstance(value["image_step_id"], str) or not value["image_step_id"]:
        raise ValueError("capture-viewer image_step_id must be a non-empty string")
    if value["format"] is not None and value["format"] != "PNG":
        raise ValueError("capture-viewer format must be null or 'PNG'")
    if type(value["accept"]) not in {bool, int}:
        raise ValueError("capture-viewer accept must be a bool or int")
    if value["registration"] not in ("class", "instance"):
        raise ValueError("capture-viewer registration must be class or instance")
    if value["hook"] not in ("show", "show_image", "show_file"):
        raise ValueError("capture-viewer hook must be show, show_image, or show_file")
    return value


def build_capture_viewer(
    value: Any,
    *,
    side: str,
    bindings: dict[str, Any],
    import_surface: Callable[[str, str], Any],
) -> Any:
    """Build the same capture subclass against the selected public side."""

    spec = _capture_viewer_spec(value)
    image_step_id = spec["image_step_id"]
    if image_step_id not in bindings:
        raise ValueError(
            "capture-viewer image_step_id must resolve to an earlier image binding"
        )
    image = bindings[image_step_id]
    if not (
        callable(getattr(image, "tobytes", None))
        and hasattr(image, "mode")
        and hasattr(image, "size")
    ):
        raise ValueError("capture-viewer image_step_id does not refer to an image")

    info = image.info
    if not isinstance(info, dict):
        raise ValueError("capture-viewer requires the image info mapping")
    events = info.setdefault("display_callbacks", [])
    if not isinstance(events, list):
        raise ValueError("image.info['display_callbacks'] must be a list")
    memory_files: dict[str, bytes] = {}
    output_index = 0

    image_show = import_surface(side, "PIL.ImageShow")
    viewer_base = getattr(image_show, "Viewer")

    def capture(self: Any, shown_image: Any, **options: Any) -> Any:
        events.append(
            {
                "viewer_id": spec["viewer_id"],
                "title": options.get("title"),
                "mode": str(getattr(shown_image, "mode", "")),
                "size": getattr(shown_image, "size", None),
                "pixels": bytes(shown_image.tobytes()),
                "options": dict(options),
                "save_options": dict(getattr(self, "options", {})),
            }
        )
        return spec["accept"]

    def capture_file(self: Any, path: str, **options: Any) -> Any:
        path_name, content = _memory_path_and_content(path, memory_files)
        if content is None:
            raise FileNotFoundError(
                errno.ENOENT, os.strerror(errno.ENOENT), path_name
            )
        events.append(
            {
                "viewer_id": spec["viewer_id"],
                "title": options.get("title"),
                "_encoded_file": content,
                "options": dict(options),
                "save_options": dict(getattr(self, "options", {})),
            }
        )
        return spec["accept"]

    def save_image(self: Any, shown_image: Any) -> str:
        nonlocal output_index
        format_name = self.get_format(shown_image)
        suffix = (
            ".ppm"
            if format_name in (None, "PPM")
            else f".{format_name.lower()}"
        )
        path = (
            f"<display-memory>/{spec['viewer_id']}-{output_index}{suffix}"
        )
        output_index += 1
        memory_files[path] = _memory_display_bytes(
            shown_image,
            format_name,
            dict(getattr(self, "options", {})),
        )
        return path

    override_name, override_callback = {
        "show": ("show", capture),
        "show_image": ("show_image", capture),
        "show_file": ("show_file", capture_file),
    }[spec["hook"]]
    attributes = {
        "format": spec["format"],
        "save_image": save_image,
        override_name: override_callback,
    }
    if spec["format"] == "PNG":
        attributes["options"] = {"compress_level": 1, "save_all": True}
    capture_viewer = type("CaptureViewer", (viewer_base,), attributes)
    if spec["registration"] == "class":
        return capture_viewer
    return capture_viewer()


def _platform_viewer_spec(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict) or set(value) != PLATFORM_VIEWER_FIELDS:
        raise ValueError("capture-platform-viewer has an invalid field set")
    if value.get("protocol") != PLATFORM_VIEWER_PROTOCOL:
        raise ValueError("unsupported display helper protocol")
    if not isinstance(value["viewer_id"], str) or not value["viewer_id"]:
        raise ValueError("capture-platform-viewer viewer_id must be non-empty")
    if not isinstance(value["image_step_id"], str) or not value["image_step_id"]:
        raise ValueError("capture-platform-viewer image_step_id must be non-empty")
    if (
        not isinstance(value["viewer_class"], str)
        or value["viewer_class"] not in PLATFORM_VIEWER_CLASSES
    ):
        raise ValueError("capture-platform-viewer viewer_class is unsupported")
    if value["launch_failure"] not in (None, "file-not-found"):
        raise ValueError("unsupported platform viewer launch failure")
    return value


def build_platform_viewer(
    value: Any,
    *,
    side: str,
    bindings: dict[str, Any],
    import_surface: Callable[[str, str], Any],
) -> Any:
    """Run a real built-in viewer method with process launches captured."""

    spec = _platform_viewer_spec(value)
    image = bindings.get(spec["image_step_id"])
    if image is None:
        raise ValueError(
            "capture-platform-viewer image_step_id must resolve to an earlier image"
        )
    info = getattr(image, "info", None)
    if not isinstance(info, dict):
        raise ValueError("capture-platform-viewer requires the image info mapping")
    events = info.setdefault("display_callbacks", [])
    if not isinstance(events, list):
        raise ValueError("image.info['display_callbacks'] must be a list")

    image_show = import_surface(side, "PIL.ImageShow")
    viewer_type = getattr(image_show, spec["viewer_class"])
    viewer_globals = viewer_type.show_file.__globals__
    process_module = viewer_globals["subprocess"]
    os_module = viewer_globals["os"]
    sys_module = viewer_globals["sys"]
    missing = object()
    memory_files: dict[str, bytes] = {}
    output_index = 0

    def display_path(value: Any, path: str) -> Any:
        if isinstance(value, str):
            return value.replace(path, "<display-file>")
        if isinstance(value, list):
            return [display_path(item, path) for item in value]
        if isinstance(value, tuple):
            return tuple(display_path(item, path) for item in value)
        if isinstance(value, dict):
            return {key: display_path(item, path) for key, item in value.items()}
        return value

    def capture_file(self: Any, path: str, **options: Any) -> int:
        path_name, encoded_file = _memory_path_and_content(path, memory_files)
        process_calls: list[dict[str, Any]] = []

        def capture_process(kind: str, args: tuple[Any, ...], kwargs: dict[str, Any]):
            normalized_args = (
                display_path(args[0], path_name)
                if len(args) == 1
                else display_path(list(args), path_name)
            )
            if (
                spec["viewer_class"] == "MacViewer"
                and kind == "Popen"
                and normalized_args
                and isinstance(normalized_args, list)
                and normalized_args[0] == sys_module.executable
            ):
                normalized_args[0] = "<python>"
            process_calls.append(
                {
                    "kind": kind,
                    "args": normalized_args,
                    "kwargs": display_path(kwargs, path_name),
                }
            )
            if spec["launch_failure"] == "file-not-found":
                raise FileNotFoundError("injected viewer executable is unavailable")
            return 0

        def popen(*args: Any, **kwargs: Any) -> int:
            capture_process("Popen", args, kwargs)
            return 0

        def call(*args: Any, **kwargs: Any) -> int:
            return capture_process("call", args, kwargs)

        def system(*args: Any, **kwargs: Any) -> int:
            return capture_process("system", args, kwargs)

        original_popen = process_module.Popen
        original_call = process_module.call
        original_system = os_module.system
        original_exists = os_module.path.exists
        original_creationflags = getattr(process_module, "CREATE_NO_WINDOW", missing)
        result = None
        error = None
        try:
            if encoded_file is None:
                raise FileNotFoundError(
                    errno.ENOENT, os.strerror(errno.ENOENT), path_name
                )
            process_module.Popen = popen
            process_module.call = call
            os_module.system = system
            os_module.path.exists = lambda candidate: str(candidate) in memory_files
            if original_creationflags is missing:
                process_module.CREATE_NO_WINDOW = 0
            result = viewer_type.show_file(self, path_name, **options)
            return result
        except Exception as exc:
            error = {"class": type(exc).__name__, "message": str(exc)}
            raise
        finally:
            process_module.Popen = original_popen
            process_module.call = original_call
            os_module.system = original_system
            os_module.path.exists = original_exists
            if original_creationflags is missing:
                delattr(process_module, "CREATE_NO_WINDOW")
            else:
                process_module.CREATE_NO_WINDOW = original_creationflags
            events.append(
                {
                    "viewer_id": spec["viewer_id"],
                    "viewer_class": spec["viewer_class"],
                    "options": dict(options),
                    "save_options": dict(getattr(self, "options", {})),
                    "process_calls": process_calls,
                    "result": result,
                    "error": error,
                    "_encoded_file": encoded_file,
                }
            )

    def save_image(self: Any, shown_image: Any) -> str:
        nonlocal output_index
        format_name = self.get_format(shown_image)
        suffix = ".ppm" if format_name in (None, "PPM") else f".{format_name.lower()}"
        path = f"<display-memory>/{spec['viewer_id']}-{output_index}{suffix}"
        output_index += 1
        memory_files[path] = _memory_display_bytes(
            shown_image,
            format_name,
            dict(getattr(self, "options", {})),
        )
        return path

    capture_viewer = type(
        "CapturedPlatformViewer",
        (viewer_type,),
        {"save_image": save_image, "show_file": capture_file},
    )
    return capture_viewer


def _contains_capture_protocol(value: Any) -> bool:
    if isinstance(value, dict):
        protocol = value.get("protocol")
        if isinstance(protocol, str) and protocol in DISPLAY_PROTOCOLS:
            return True
        return any(_contains_capture_protocol(item) for item in value.values())
    if isinstance(value, (list, tuple)):
        return any(_contains_capture_protocol(item) for item in value)
    return False


def is_display_workflow(case: dict[str, Any]) -> bool:
    for step in case.get("steps", []):
        surface = step.get("surface")
        operation = step.get("operation")
        if (surface, operation) == _DISPLAY_IMAGE_OPERATION:
            return True
        if isinstance(surface, str) and (
            surface == _DISPLAY_SURFACE_PREFIX
            or surface.startswith(f"{_DISPLAY_SURFACE_PREFIX}.")
        ):
            return True
        if _contains_capture_protocol(step.get("receiver")):
            return True
        if _contains_capture_protocol(step.get("arguments", {})):
            return True
    return False


@contextmanager
def isolated_viewer_registry(
    side: str,
    case: dict[str, Any],
    import_surface: Callable[[str, str], Any],
) -> Iterator[None]:
    """Keep platform viewers out of a controlled display workflow."""

    if not is_display_workflow(case):
        yield
        return

    try:
        image_show = import_surface(side, "PIL.ImageShow")
    except (ImportError, KeyError):
        # Let the actual public workflow operation expose an unavailable
        # target module through the normal parity error result.
        yield
        return

    registry = getattr(image_show, "_viewers", None)
    if type(registry) is not list:
        raise RuntimeError(
            "cannot safely isolate display workflow: "
            "PIL.ImageShow._viewers is unavailable"
        )

    snapshot = list(registry)
    try:
        registry.clear()
    except Exception:
        raise RuntimeError(
            "cannot safely isolate display workflow: "
            "PIL.ImageShow._viewers could not be cleared"
        ) from None

    try:
        yield
    finally:
        registry[:] = snapshot
        if getattr(image_show, "_viewers", None) is not registry:
            image_show._viewers = registry
