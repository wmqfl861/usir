# SPDX-License-Identifier: AGPL-3.0-only
"""What the reference implementation answers where the test vectors cannot say.

Every published case has a single fault, so the vectors do not show which fault is
reported first. The reference answers like the core library's parser: syntax faults
and the 129th level of nesting where they occur in the text, before the faults after
them, the others in the order of the text. WP4's differential tests compare the two
on inputs with several faults.
"""

import pytest

from testvectors import usir_ref as ref


def _reason(text: str) -> str:
    try:
        ref.canonical_json(ref.parse_json(text))
    except ref.CanonicalJsonError as e:
        return str(e)
    return "ok"


def _arrays(levels: int) -> str:
    return "[" * levels + "]" * levels


@pytest.mark.parametrize(
    ("text", "reason"),
    [
        ('{"a":1.5,"b":99999999999999999}', "float_not_allowed"),
        ('{"a":99999999999999999,"b":1.5}', "integer_out_of_range"),
        ('{"a": 123456789012345678, "b": }', "invalid_json"),
        ('{"a":-' + "9" * 17 + "}", "integer_out_of_range"),
        ('{"a":1' + "0" * 4999 + "}", "integer_out_of_range"),
        ('{"a":9007199254740992}', "integer_out_of_range"),
        ('{"a":-9007199254740991}', "ok"),
        (_arrays(128), "ok"),
        (_arrays(129), "invalid_json"),
        (_arrays(100_000), "invalid_json"),
        ('{"a":1.5,"b":' + _arrays(128) + "}", "invalid_json"),
        ('{"a":1.5,"b":' + _arrays(127) + "}", "float_not_allowed"),
        # The 129th level is reported where it opens, before the faults after it.
        ("[" * 129 + "]" * 128 + ",NaN]", "invalid_json"),
        ('{"a":1,"b":' + _arrays(128) + ',"a":2}', "invalid_json"),
        ('{"a":1,"b":' + _arrays(127) + ',"a":2}', "duplicate_key"),
        ("[NaN," + _arrays(129) + "]", "float_not_allowed"),
    ],
)
def test_the_first_fault_in_the_order_of_the_core_parser(text: str, reason: str) -> None:
    assert _reason(text) == reason


def test_verify_checks_the_nesting_that_canonical_json_leaves_to_it() -> None:
    seed = bytes(range(32))
    deep: object = 0
    for _ in range(ref.MAX_DEPTH):
        deep = [deep]
    # 129 levels with the signed object: the generators sign such objects for
    # vectors that verifiers must reject.
    signed = ref.sign({"ctx": "usir:test:v1", "d": deep}, seed)
    assert ref.verify(signed, "usir:test:v1", ref.public_key(seed)) == "invalid_json"
    shallower = ref.sign({"ctx": "usir:test:v1", "d": deep[0]}, seed)
    assert ref.verify(shallower, "usir:test:v1", ref.public_key(seed)) == "valid"
