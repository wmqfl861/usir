# SPDX-License-Identifier: AGPL-3.0-only
"""What an accepted event leaves of the ones before it. Which events are accepted:
test_layer1.py and test_reconciler.py."""

from __future__ import annotations

from usir_synapse.community import events as ev
from usir_synapse.community.rules import Desired


def test_a_community_that_became_invite_only_at_the_same_moment_is_not_listed() -> None:
    """Neither of the two knew of the other when it was checked."""
    settings = {
        "v": 1,
        "owner": "@owner:hs1.usir.test",
        "join_mode": "approval",
        "retention_days": 90,
        "history_visible": True,
        "file_uploaders": "members",
    }
    listing = {"v": 1, "listed": True, "category": "books", "tags": ["读书"], "lang": "zh"}
    listed = (ev.LISTING, "", ev.parse_listing(listing))
    invite_only = (ev.SETTINGS, "", ev.parse_settings({**settings, "join_mode": "invite"}))
    for first, second in ((listed, invite_only), (invite_only, listed)):
        desired, left = Desired(settings=ev.parse_settings(settings)).apply(*first)
        assert left == {}
        desired, left = desired.apply(*second)
        assert desired.settings.join_mode == "invite"
        assert desired.listing == ev.parse_listing({**listing, "listed": False})
        assert left == {(ev.LISTING, ""): {**listing, "listed": False}}
