#!/usr/bin/env python3
"""Verify Kotlin NativeAudio declarations against exported Rust JNI signatures."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
KOTLIN_PATH = ROOT / "app/src/main/java/com/waizusora/flowery/NativeAudio.kt"
RUST_ROOT = ROOT / "native" / "src"

# JNI object wrappers are used for reference types; primitive Kotlin values map
# to the JNI ABI types (Rust's f32 is the ABI-equivalent of jfloat).
KOTLIN_TO_RUST_ARGUMENT = {
    "String": {"JString"},
    "ByteArray": {"JByteArray"},
    "LongArray": {"JLongArray"},
    "Int": {"jint"},
    "Long": {"jlong"},
    "Float": {"f32", "jfloat"},
    "Boolean": {"jboolean"},
}
KOTLIN_TO_RUST_RETURN = {
    "String": {"jstring"},
    "ByteArray": {"jbyteArray"},
    "LongArray": {"jlongArray"},
    "Int": {"jint"},
    "Long": {"jlong"},
    "Float": {"f32", "jfloat"},
    "Boolean": {"jboolean"},
    "Unit": {"void"},
}


def normalize_rust_type(value: str) -> str:
    value = value.strip()
    if value in {"", "()"}:
        return "void"
    value = re.sub(r"<.*>$", "", value)
    return value.rsplit("::", 1)[-1]


def split_parameters(value: str) -> list[str]:
    # JNI declarations in this project use simple comma-separated parameter
    # types; retain a depth counter so generic wrappers remain safe.
    parts: list[str] = []
    start = 0
    depth = 0
    for index, char in enumerate(value):
        if char == "<":
            depth += 1
        elif char == ">":
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(value[start:index].strip())
            start = index + 1
    tail = value[start:].strip()
    if tail:
        parts.append(tail)
    return parts


def kotlin_declarations() -> dict[str, tuple[list[str], str]]:
    declarations: dict[str, tuple[list[str], str]] = {}
    for line in KOTLIN_PATH.read_text(encoding="utf-8").splitlines():
        match = re.search(
            r"external\s+fun\s+(native[A-Za-z0-9_]+)\s*\(([^)]*)\)\s*(?::\s*([A-Za-z0-9_?]+))?",
            line,
        )
        if not match:
            continue
        name, raw_parameters, raw_return = match.groups()
        parameters: list[str] = []
        for parameter in split_parameters(raw_parameters):
            typed = re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*\s*:\s*([A-Za-z0-9_]+)\??", parameter)
            if typed is None:
                raise ValueError(f"Cannot parse Kotlin parameter for {name}: {parameter}")
            parameters.append(typed.group(1))
        return_type = (raw_return or "Unit").removesuffix("?")
        declarations[name] = (parameters, return_type)
    return declarations


def rust_exports() -> dict[str, tuple[list[str], str]]:
    exports: dict[str, tuple[list[str], str]] = {}
    pattern = re.compile(
        r'pub\s+extern\s+"system"\s+fn\s+'
        r"Java_com_waizusora_flowery_NativeAudio_(native[A-Za-z0-9_]+)"
        r"(?:<[^>]+>)?\s*\(([^)]*)\)\s*(?:->\s*([^\{]+))?\{",
        re.MULTILINE,
    )
    for path in sorted(RUST_ROOT.rglob("*.rs")):
        source = path.read_text(encoding="utf-8")
        for match in pattern.finditer(source):
            name, raw_parameters, raw_return = match.groups()
            parameters = split_parameters(raw_parameters)
            # Every exported NativeAudio method is a Kotlin object/static JNI
            # call and therefore starts with JNIEnv and jclass wrappers.
            if len(parameters) < 2:
                raise ValueError(f"JNI environment/class parameters missing: {path}:{name}")
            native_parameters: list[str] = []
            for parameter in parameters[2:]:
                if ":" not in parameter:
                    raise ValueError(f"Cannot parse Rust parameter for {name}: {parameter}")
                native_parameters.append(normalize_rust_type(parameter.split(":", 1)[1]))
            return_type = normalize_rust_type(raw_return or "void")
            exports[name] = (native_parameters, return_type)
    return exports


def verify_names(declared: set[str], exported: set[str]) -> bool:
    missing = sorted(declared - exported)
    stale = sorted(exported - declared)
    if missing:
        print(f"Missing native JNI exports: {', '.join(missing)}", file=sys.stderr)
    if stale:
        print(f"Native JNI exports without Kotlin declarations: {', '.join(stale)}", file=sys.stderr)
    if not missing and not stale:
        print(f"JNI symbol names match: {len(declared)} declarations")
        return True
    return False


def verify_signatures(
    declarations: dict[str, tuple[list[str], str]],
    exports: dict[str, tuple[list[str], str]],
) -> bool:
    ok = True
    for name, (kotlin_parameters, kotlin_return) in sorted(declarations.items()):
        if name not in exports:
            continue
        rust_parameters, rust_return = exports[name]
        if len(kotlin_parameters) != len(rust_parameters):
            print(
                f"{name}: parameter count mismatch "
                f"(Kotlin {len(kotlin_parameters)}, Rust {len(rust_parameters)})",
                file=sys.stderr,
            )
            ok = False
            continue
        for index, (kotlin_type, rust_type) in enumerate(zip(kotlin_parameters, rust_parameters), 1):
            allowed = KOTLIN_TO_RUST_ARGUMENT.get(kotlin_type)
            if allowed is None or rust_type not in allowed:
                print(
                    f"{name} parameter {index}: Kotlin {kotlin_type} is incompatible with Rust {rust_type}",
                    file=sys.stderr,
                )
                ok = False
        allowed_returns = KOTLIN_TO_RUST_RETURN.get(kotlin_return)
        if allowed_returns is None or rust_return not in allowed_returns:
            print(
                f"{name} return: Kotlin {kotlin_return} is incompatible with Rust {rust_return}",
                file=sys.stderr,
            )
            ok = False
    if ok:
        print(f"JNI parameter and return types match: {len(declarations)} declarations")
    return ok


def verify_parser_fixtures() -> bool:
    # Keep the supported JNI ABI mapping covered even if a production method
    # does not currently use every primitive/reference type.
    fixtures = {
        "String": "JString",
        "ByteArray": "JByteArray",
        "LongArray": "JLongArray",
        "Int": "jint",
        "Long": "jlong",
        "Float": "f32",
        "Boolean": "jboolean",
    }
    for kotlin_type, rust_type in fixtures.items():
        if rust_type not in KOTLIN_TO_RUST_ARGUMENT[kotlin_type]:
            print(f"JNI type mapping fixture failed: {kotlin_type}", file=sys.stderr)
            return False
    if "void" not in KOTLIN_TO_RUST_RETURN["Unit"]:
        print("JNI Unit/void mapping fixture failed", file=sys.stderr)
        return False
    print("JNI ABI type-mapping fixtures passed")
    return True


def main() -> int:
    declarations = kotlin_declarations()
    exports = rust_exports()
    ok = verify_names(set(declarations), set(exports))
    ok = verify_signatures(declarations, exports) and ok
    ok = verify_parser_fixtures() and ok
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
