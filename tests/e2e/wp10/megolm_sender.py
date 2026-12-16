# SPDX-License-Identifier: AGPL-3.0-only
"""The sending side of Megolm, for the report check (reports.py): a new session, its
messages and exports of it. Runs inside the hs1 container, which has ``cryptography``
and the module (its ratchet and key derivation, usir_synapse.governance.megolm):

    docker compose ... exec -T hs1 python3 - < megolm_sender.py

Reads a JSON request on stdin, ``{"events": [<plaintext event>...], "export_at":
[<index>...]}``, and writes ``{"session_id", "ciphertexts", "exports"}``: message i is
encrypted at index i. Only for testing: the session is random and thrown away. That the
module's Megolm agrees with another implementation is checked against vodozemac in
server/synapse-modules/tests/governance/test_megolm.py.
"""

import base64
import hmac
import json
import secrets
import sys

from cryptography.hazmat.primitives import padding, serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

from usir_synapse.governance.megolm import MAC_BYTES, advance, message_keys


def varint(value):
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def b64(data):
    return base64.b64encode(data).decode("ascii").rstrip("=")


def b64url(data):
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def main():
    request = json.load(sys.stdin)
    ratchet = tuple(secrets.token_bytes(32) for _ in range(4))
    signing = Ed25519PrivateKey.generate()
    public = signing.public_key().public_bytes(
        serialization.Encoding.Raw, serialization.PublicFormat.Raw
    )
    ciphertexts = []
    for index, event in enumerate(request["events"]):
        keys = message_keys(advance(ratchet, 0, index))
        padder = padding.PKCS7(128).padder()
        padded = padder.update(json.dumps(event).encode()) + padder.finalize()
        encryptor = Cipher(algorithms.AES(keys.aes_key), modes.CBC(keys.iv)).encryptor()
        ciphertext = encryptor.update(padded) + encryptor.finalize()
        body = bytes([3, 0x08]) + varint(index) + b"\x12" + varint(len(ciphertext)) + ciphertext
        mac = hmac.digest(keys.mac_key, body, "sha256")[:MAC_BYTES]
        ciphertexts.append(b64(body + mac + signing.sign(body + mac)))
    exports = {}
    for index in request["export_at"]:
        parts = advance(ratchet, 0, index)
        exports[str(index)] = b64url(
            bytes([1]) + index.to_bytes(4, "big") + b"".join(parts) + public
        )
    json.dump(
        {"session_id": b64(public), "ciphertexts": ciphertexts, "exports": exports}, sys.stdout
    )


main()
