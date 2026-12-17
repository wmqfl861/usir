# SPDX-License-Identifier: AGPL-3.0-only
"""Reference encoding of the C5 frames (contracts/proto/usir/p2p/v1/frame.proto).

Compiles frame.proto with grpcio-tools' protoc into a temporary directory and
encodes with the protobuf runtime that comes with it, deterministically. It
exists only to generate contracts/testvectors/p2p/frames.json; the core library
uses prost and is tested against the vectors.
"""

from __future__ import annotations

import importlib.util
import pathlib
import subprocess
import sys
import tempfile
from functools import cache
from types import ModuleType
from typing import Any

from google.protobuf import json_format

ROOT = pathlib.Path(__file__).resolve().parents[3]
PROTO_ROOT = ROOT / "contracts" / "proto"
FRAME_PROTO = "usir/p2p/v1/frame.proto"


@cache
def frame_module() -> ModuleType:
    """The generated Python module of frame.proto."""
    out = pathlib.Path(tempfile.mkdtemp(prefix="usir-frame-"))
    result = subprocess.run(
        [sys.executable, "-m", "grpc_tools.protoc", f"--proto_path={PROTO_ROOT}", f"--python_out={out}", FRAME_PROTO],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(f"protoc failed: {result.stderr.strip()}")
    path = out / "usir" / "p2p" / "v1" / "frame_pb2.py"
    spec = importlib.util.spec_from_file_location("usir_p2p_v1_frame_pb2", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def encode(frame: dict[str, Any]) -> bytes:
    """The bytes of a frame given in the proto3 JSON mapping (field names as in the .proto)."""
    message = json_format.ParseDict(frame, frame_module().Frame())
    return message.SerializeToString(deterministic=True)


def decode(data: bytes) -> dict[str, Any]:
    """A frame in the canonical proto3 JSON mapping: 64-bit numbers as strings,
    bytes in standard base64, enums by name, fields with their default value left out."""
    message = frame_module().Frame()
    message.ParseFromString(data)
    message.DiscardUnknownFields()
    return json_format.MessageToDict(message, preserving_proto_field_name=True)
