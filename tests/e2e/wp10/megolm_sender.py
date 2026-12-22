# SPDX-License-Identifier: AGPL-3.0-only
"""The app's side of a reported Megolm message, for the report checks (reports.py,
handover.py): a new session, its messages and the key of each. ``megolm_session`` in
devenv.py runs it in the hs1 container, which has ``cryptography``, with the request on
stdin: ``{"events": [<plaintext event>...]}``. The answer is ``{"session_id",
"ciphertexts", "message_keys"}``: message i is encrypted at index i, and its key is
what the app hands over when that message is reported (MegolmMessageKey in
contracts/http/client-governance.yaml). In a text, U+DC80 to U+DCFF stand for the
bytes 80 to FF, which are no UTF-8 (Python's ``surrogateescape``).

Only for testing: the session is random and thrown away. It has none of the module's
code, so the two sides of the format do not come from one place. That both agree with
another implementation is checked against vodozemac in
server/synapse-modules/tests/governance/test_megolm.py.
"""

import base64
import hmac
import json
import secrets
import sys

from cryptography.hazmat.primitives import hashes, padding, serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.hkdf import HKDFExpand

MAC_BYTES = 8


def varint(value):
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def b64(data):
    return base64.b64encode(data).decode("ascii").rstrip("=")


def b64url(data):
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def main():
    events = json.load(sys.stdin)["events"]
    if len(events) > 256:
        raise SystemExit("only the last part of the ratchet moves here: 256 messages at most")
    ratchet = [secrets.token_bytes(32) for _ in range(4)]
    signing = Ed25519PrivateKey.generate()
    public = signing.public_key().public_bytes(
        serialization.Encoding.Raw, serialization.PublicFormat.Raw
    )
    ciphertexts, message_keys = [], []
    for index, event in enumerate(events):
        # HKDF-SHA-256 in its two halves: what the first extracts is the message's key.
        key = hmac.digest(bytes(32), b"".join(ratchet), "sha256")
        keys = HKDFExpand(hashes.SHA256(), 80, b"MEGOLM_KEYS").derive(key)
        aes_key, mac_key, iv = keys[:32], keys[32:64], keys[64:]
        plaintext = json.dumps(event, ensure_ascii=False, separators=(",", ":"))
        padder = padding.PKCS7(128).padder()
        padded = padder.update(plaintext.encode("utf-8", "surrogateescape")) + padder.finalize()
        encryptor = Cipher(algorithms.AES(aes_key), modes.CBC(iv)).encryptor()
        ciphertext = encryptor.update(padded) + encryptor.finalize()
        body = bytes([3, 0x08]) + varint(index) + b"\x12" + varint(len(ciphertext)) + ciphertext
        signed = body + hmac.digest(mac_key, body, "sha256")[:MAC_BYTES]
        ciphertexts.append(b64(signed + signing.sign(signed)))
        message_keys.append(b64url(key))
        ratchet[3] = hmac.digest(ratchet[3], b"\x03", "sha256")
    json.dump(
        {"session_id": b64(public), "ciphertexts": ciphertexts, "message_keys": message_keys},
        sys.stdout,
    )


main()
