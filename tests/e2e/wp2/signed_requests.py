# SPDX-License-Identifier: AGPL-3.0-only
"""Runs in the container of a development homeserver (``harness.ask_as``): asks another
server for things, with requests that this server signs.

argv: the name of the other server, and [[method, path, body or null], ...] as JSON. Prints
[[status, answer], ...]."""

import json
import ssl
import sys
import urllib.error
import urllib.request
from pathlib import Path

from signedjson.key import read_signing_keys
from signedjson.sign import sign_json

SUFFIX = ".signing.key"


def ask(origin, key, destination, method, path, body):
    signed = {"method": method, "uri": path, "origin": origin, "destination": destination}
    if body is not None:
        signed["content"] = body
    [(key_id, signature)] = sign_json(signed, origin, key)["signatures"][origin].items()
    request = urllib.request.Request(
        f"https://{destination}{path}",
        data=None if body is None else json.dumps(body).encode(),
        method=method,
        headers={
            "Authorization": f'X-Matrix origin="{origin}",destination="{destination}",'
            f'key="{key_id}",sig="{signature}"',
            "Content-Type": "application/json",
        },
    )
    trusted = ssl.create_default_context(cafile="/data/ingress-ca.crt")
    try:
        with urllib.request.urlopen(request, timeout=60, context=trusted) as response:  # noqa: S310
            return response.status, json.load(response)
    except urllib.error.HTTPError as e:
        return e.code, json.load(e)


def main():
    destination, requests = sys.argv[1], json.loads(sys.argv[2])
    [key_file] = Path("/data").glob(f"*{SUFFIX}")
    with key_file.open() as file:
        [key] = read_signing_keys(file)
    origin = key_file.name.removesuffix(SUFFIX)
    json.dump([ask(origin, key, destination, *request) for request in requests], sys.stdout)


main()
