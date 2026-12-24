# SPDX-License-Identifier: AGPL-3.0-only
"""The repair of Synapse's too-early wakeups (``common/wakeups.py``), and a check that Synapse
still has what the repair reaches into (issue #1163). The timing itself is measured on a real
Synapse with PostgreSQL on two servers, which is run outside the unit tests.
"""

from __future__ import annotations

import inspect
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import synapse
from synapse.types import StreamKeyType

from usir_synapse.common.testing import resolve
from usir_synapse.common.wakeups import STREAM_GENERATORS, Wakeups


class FakeGen:
    """A Synapse id generator, as far as the repair reads it."""

    def __init__(self) -> None:
        #: Ids written but perhaps not yet readable (a lower one may still be in flight).
        self._finished_ids: set[int] = set()
        #: Everything up to here is written and can be read.
        self._token = 0

    def get_current_token(self) -> int:
        return self._token


class FakeNotifier:
    def __init__(self) -> None:
        self.woke: list[tuple[Any, Any]] = []

    def on_new_event(
        self, stream_key: Any, new_token: Any, users: Any = None, rooms: Any = None
    ) -> None:
        self.woke.append((stream_key, new_token))


class FakeSender:
    def __init__(self) -> None:
        self.sent: list[tuple[list[str], bool]] = []

    async def send_device_messages(self, destinations: Any, immediate: bool = True) -> None:
        self.sent.append((list(destinations), immediate))


class FakeReplication:
    def __init__(self) -> None:
        self.callbacks: list[Any] = []

    def add_replication_callback(self, cb: Any) -> None:
        self.callbacks.append(cb)


class FakeStore:
    def __init__(self, gens: dict[Any, FakeGen]) -> None:
        for key, name in STREAM_GENERATORS.items():
            setattr(self, name, gens[key])


class FakeHs:
    def __init__(
        self, store: FakeStore, notifier: FakeNotifier, sender: FakeSender, rep: FakeReplication
    ) -> None:
        self._store, self._notifier, self._sender, self._rep = store, notifier, sender, rep
        #: What the repair asked to run again as a background process: (func, args).
        self.background: list[tuple[Any, tuple[Any, ...]]] = []

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self._store)

    def get_notifier(self) -> FakeNotifier:
        return self._notifier

    def get_federation_sender(self) -> FakeSender:
        return self._sender

    def get_replication_notifier(self) -> FakeReplication:
        return self._rep

    def run_as_background_process(self, desc: str, func: Any, *args: Any) -> None:
        self.background.append((func, args))


def install() -> tuple[
    Wakeups, dict[Any, FakeGen], FakeHs, FakeNotifier, FakeSender, FakeReplication
]:
    gens = {key: FakeGen() for key in STREAM_GENERATORS}
    notifier, sender, rep = FakeNotifier(), FakeSender(), FakeReplication()
    hs = FakeHs(FakeStore(gens), notifier, sender, rep)
    wakeups = Wakeups(SimpleNamespace(api=SimpleNamespace(_hs=hs)))  # type: ignore[arg-type]
    wakeups.install()
    return wakeups, gens, hs, notifier, sender, rep


def fire(rep: FakeReplication) -> None:
    """What ``add_replication_callback`` runs after every id is written."""
    for cb in list(rep.callbacks):
        cb()


def test_a_reader_woken_too_early_is_woken_again_once_its_id_can_be_read() -> None:
    wakeups, gens, _hs, notifier, _sender, rep = install()
    gen = gens[StreamKeyType.TO_DEVICE]
    gen._finished_ids, gen._token = {5}, 4  # id 5 is written, but only up to 4 can be read
    notifier.on_new_event(StreamKeyType.TO_DEVICE, 5)
    assert notifier.woke == [(StreamKeyType.TO_DEVICE, 5)]  # woken once, a step too early
    assert len(wakeups._early) == 1
    fire(rep)  # 5 still cannot be read: nothing to do yet
    assert notifier.woke == [(StreamKeyType.TO_DEVICE, 5)]
    assert wakeups.again == 0
    gen._token = 5  # now it can
    fire(rep)
    assert notifier.woke == [(StreamKeyType.TO_DEVICE, 5), (StreamKeyType.TO_DEVICE, 5)]
    assert wakeups.again == 1
    assert wakeups._early == []


def test_a_reader_is_not_woken_again_when_its_id_could_already_be_read() -> None:
    wakeups, gens, _hs, notifier, _sender, rep = install()
    gens[StreamKeyType.ACCOUNT_DATA]._finished_ids = set()  # nothing in flight below it
    notifier.on_new_event(StreamKeyType.ACCOUNT_DATA, 9)
    assert notifier.woke == [(StreamKeyType.ACCOUNT_DATA, 9)]
    assert wakeups._early == []
    fire(rep)
    assert wakeups.again == 0


def test_a_device_message_to_another_server_is_sent_again() -> None:
    wakeups, gens, hs, _notifier, sender, rep = install()
    gen = gens[StreamKeyType.TO_DEVICE]
    gen._finished_ids, gen._token = {7}, 6
    resolve(sender.send_device_messages(["other.example"]))  # the wrapped method
    assert sender.sent == [(["other.example"], True)]  # tried once, read nothing yet
    assert len(wakeups._early) == 1
    gen._token = 7
    fire(rep)
    assert wakeups.again == 1
    assert len(hs.background) == 1  # a re-send was scheduled
    func, args = hs.background[0]
    resolve(func(*args))
    assert sender.sent == [(["other.example"], True), (["other.example"], True)]


def test_install_is_a_safe_no_op_without_a_real_homeserver() -> None:
    wakeups = Wakeups(SimpleNamespace(api=SimpleNamespace()))  # type: ignore[arg-type]
    wakeups.install()  # a test double of ModuleApi has no _hs: nothing is wrapped
    wakeups._look()
    assert wakeups.again == 0


def test_install_is_a_safe_no_op_when_the_store_has_no_id_generators() -> None:
    # Another package's store double (e.g. tests/community/wp2_fakes) carries no id
    # generators; the whole module, loaded in its tests, must not fail when install()
    # reaches for them (issue #1163).
    hs = FakeHs(SimpleNamespace(), FakeNotifier(), FakeSender(), FakeReplication())  # type: ignore[arg-type]
    wakeups = Wakeups(SimpleNamespace(api=SimpleNamespace(_hs=hs)))  # type: ignore[arg-type]
    wakeups.install()
    assert hs._rep.callbacks == []  # install bailed before wrapping anything


def test_synapse_still_has_what_the_repair_reaches_into() -> None:
    """If this fails after an upgrade, look at whether common/wakeups.py still fits."""
    from synapse.federation.sender import FederationSender
    from synapse.notifier import Notifier, ReplicationNotifier
    from synapse.server import HomeServer
    from synapse.storage.util.id_generators import MultiWriterIdGenerator

    for key in STREAM_GENERATORS:
        assert hasattr(StreamKeyType, key.name), key
    # The generator keeps the written-but-unreadable ids and tells how far can be read.
    assert "_finished_ids" in inspect.getsource(MultiWriterIdGenerator.__init__)
    assert hasattr(MultiWriterIdGenerator, "get_current_token")
    # The store builds the five generators under the names the repair reads.
    main = Path(synapse.__file__).parent / "storage" / "databases" / "main"
    source = "\n".join(path.read_text(encoding="utf-8") for path in main.glob("*.py"))
    for name in STREAM_GENERATORS.values():
        assert f"self.{name}" in source, name
    # The methods the repair wraps, with the parameters it passes.
    assert set(inspect.signature(Notifier.on_new_event).parameters) >= {
        "stream_key",
        "new_token",
        "users",
        "rooms",
    }
    assert set(inspect.signature(FederationSender.send_device_messages).parameters) >= {
        "destinations",
        "immediate",
    }
    # install() registers on hs.get_replication_notifier(), a ReplicationNotifier, not the
    # Notifier -- both carry a same-named method today, so guard the one actually called.
    assert hasattr(ReplicationNotifier, "add_replication_callback")
    for method in (
        "get_notifier",
        "get_federation_sender",
        "get_replication_notifier",
        "get_datastores",
        "run_as_background_process",
    ):
        assert hasattr(HomeServer, method), method
