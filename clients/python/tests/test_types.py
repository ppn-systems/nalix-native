import ast
import inspect
import re
from enum import IntEnum
from pathlib import Path
from typing import Any

import pytest

import nalix

PACKAGE = Path(nalix.__file__).parent
NATIVE = Path(__file__).resolve().parents[2] / "native/src/abstractions"


@pytest.mark.parametrize(
    ("enum", "file", "name"),
    [
        (nalix.ControlType, "networking/protocols.rs", "ControlType"),
        (nalix.ProtocolReason, "networking/protocols.rs", "ProtocolReason"),
        (nalix.ProtocolAdvice, "networking/protocols.rs", "ProtocolAdvice"),
        (nalix.CipherSuite, "security.rs", "CipherSuiteType"),
    ],
)
def test_wire_enums_are_those_of_the_rust_client(enum: type[IntEnum], file: str, name: str) -> None:
    body = re.search(name + r": u\d+ \{(.*?)\n    \}", (NATIVE / file).read_text(), re.S)
    assert body
    expected = {key: int(value, 0) for key, value in re.findall(r"([A-Z][A-Z0-9_]*) = (\w+),", body[1])}
    assert {member.name: member.value for member in enum} == expected


def test_status_codes_are_those_of_the_rust_client() -> None:
    body = re.search(r"enum StatusCode \{(.*?)\}", (NATIVE / "status.rs").read_text(), re.S)
    assert body
    expected = {key.lower(): int(value) for key, value in re.findall(r"(\w+) = (\d+)", body[1])}
    assert {code.name.replace("_", "").lower(): code.value for code in nalix.StatusCode} == expected


def test_unknown_numbers_are_kept() -> None:
    reason = nalix.ProtocolReason(12345)
    assert reason == 12345 and reason.name == "UNKNOWN_12345"
    with pytest.raises(ValueError):
        nalix.StatusCode(99)


def test_packet() -> None:
    packet = nalix.Packet(0x0200, b"hello", priority=2, sequence_id=7)
    assert packet.encode() == b"\x00\x02\x00\x02\x07\x00hello"
    assert nalix.Packet.decode(packet.encode()) == packet
    assert (packet.opcode, packet.payload, packet.priority, packet.sequence_id) == (0x0200, b"hello", 2, 7)
    with pytest.raises(nalix.NalixError) as failure:
        nalix.Packet.decode(b"123")
    assert failure.value.code is nalix.StatusCode.OUT_OF_RANGE


def stub_signatures() -> dict[str, list[inspect.Signature]]:
    """Of the stubs, by class and method, one for each overload."""
    found: dict[str, list[inspect.Signature]] = {}
    for each in ast.parse((PACKAGE / "_nalix.pyi").read_text()).body:
        if isinstance(each, ast.ClassDef) and each.name in nalix.__all__:
            for method in each.body:
                # PyO3 has other names for the parameters of special methods, and properties have none.
                if isinstance(method, ast.FunctionDef) and (method.name[0] != "_" or method.name == "__new__"):
                    if "property" not in map(ast.unparse, method.decorator_list):
                        scope: dict[str, Any] = {}
                        exec(f"from __future__ import annotations\ndef call({ast.unparse(method.args)}): ...", scope)
                        found.setdefault(f"{each.name}.{method.name}", []).append(inspect.signature(scope["call"]))
    return found


@pytest.mark.parametrize(("name", "overloads"), stub_signatures().items())
def test_stubs_have_the_real_signatures(name: str, overloads: list[inspect.Signature]) -> None:
    owner, method = name.split(".")
    actual = getattr(nalix, owner) if method == "__new__" else getattr(getattr(nalix, owner), method)
    real = [p for p in inspect.signature(actual).parameters.values() if p.name != "self"]
    for overload in overloads:
        stub = [p for p in overload.parameters.values() if p.name not in ("self", "cls")]
        assert [(p.name, p.kind) for p in stub] == [(p.name, p.kind) for p in real]
    for parameter in real:
        if parameter.default is not ...:  # what PyO3 says of an expression
            assert parameter.default in [each.parameters[parameter.name].default for each in overloads], parameter.name


def test_options_are_those_of_the_rust_client() -> None:
    source = (NATIVE.parent / "sdk/options/session_options.rs").read_text()
    body = re.search(r"\n        Self \{(.*?)\n        \}", source, re.S)
    assert body
    rust = {}
    for name, value in re.findall(r"(\w+): (.*),\n", body[1] + "\n"):
        value = value.replace("DEFAULT_SUBPROTOCOL.to_owned()", "'nalix.v1'").replace("url.into()", "None")
        value = value.replace("Vec::new()", "...").replace("false", "False").replace("true", "True")
        value = re.sub(r"Some\((.*)\)$", r"\1", value)
        value = re.sub(r"Duration::from_(\w+)\((\d+)\)", lambda m: m[2] if m[1] == "secs" else f"{m[2]} / 1000", value)
        rust[name] = eval(value)
    python = {p.name: p.default for p in stub_signatures()["Session.__new__"][0].parameters.values() if p.name != "cls"}
    assert python.pop("state") is None
    assert python.pop("url") is inspect.Parameter.empty and rust.pop("url") is None
    assert python == rust


def test_generic_types_work_at_runtime() -> None:
    assert nalix.PacketStream[int].__origin__ is nalix.PacketStream  # type: ignore[attr-defined]
    assert nalix.PacketChannel[int].__origin__ is nalix.PacketChannel  # type: ignore[attr-defined]
