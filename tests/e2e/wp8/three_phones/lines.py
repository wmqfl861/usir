# SPDX-License-Identifier: AGPL-3.0-only
"""The line of one phone to the servers: a proxy on this machine, over which everything goes
that is for a server. It can be slow, say nothing for a while, and lose its connections.
"""

from __future__ import annotations

import asyncio
import threading
from collections.abc import Callable

#: How much goes over the line at once, in bytes. A slow one takes little, so that it is not
#: busy with one thing for long.
AT_ONCE, AT_ONCE_WHEN_SLOW = 65_536, 2_048
#: So many pieces are on their way at most.
ON_THEIR_WAY = 256


class _Connection:
    """One connection of the phone, as far as the line has it."""

    def __init__(self, writers: list[asyncio.StreamWriter]) -> None:
        self.writers = writers
        self.is_lost = False


class Line:
    """Is good at first, and lasts as long as this program."""

    def __init__(self) -> None:
        #: How many bytes come over it in a second, None for no limit, and how many seconds
        #: each of them is on its way.
        self._rate: float | None = None
        self._delay = 0.0
        self._silent_until = self._free_at = 0.0
        self._connections: set[_Connection] = set()
        #: asyncio itself forgets the tasks that wait.
        self._tasks: set[asyncio.Task[None]] = set()
        self._loop = asyncio.new_event_loop()
        self._never = asyncio.Event()
        self._port = 0
        is_there = threading.Event()
        threading.Thread(target=self._run, args=(is_there,), daemon=True).start()
        is_there.wait()

    @property
    def environment(self) -> dict[str, str]:
        """What a program needs to know to go over this line."""
        url = f"http://127.0.0.1:{self._port}"
        return {"HTTPS_PROXY": url, "https_proxy": url, "NO_PROXY": "", "no_proxy": ""}

    def is_good(self) -> None:
        self._soon(lambda: self._be(None, 0))

    def is_slow(self, rate: float, delay: float) -> None:
        """`rate` is in bytes in a second, and `delay` in seconds for each way."""
        self._soon(lambda: self._be(rate, delay))

    def is_silent(self, seconds: float) -> None:
        """Nothing comes over it for so long, and then all of it."""

        def so() -> None:
            self._silent_until = self._loop.time() + seconds

        self._soon(so)

    def cuts_all(self) -> None:
        """The connections that there are break, and both ends hear of it."""

        def so() -> None:
            for writer in (writer for one in self._connections for writer in one.writers):
                writer.transport.abort()
            self._connections.clear()

        self._soon(so)

    def loses_all(self) -> None:
        """Nothing comes any more over the connections that there are, and nobody hears of it:
        so it is when a phone goes from one network to another.
        """

        def so() -> None:
            for one in self._connections:
                one.is_lost = True
            self._connections.clear()

        self._soon(so)

    # Everything below happens in the line's own thread.

    def _soon(self, do: Callable[[], None]) -> None:
        self._loop.call_soon_threadsafe(do)

    def _be(self, rate: float | None, delay: float) -> None:
        self._rate, self._delay = rate, delay
        self._silent_until = self._free_at = 0.0

    def _run(self, is_there: threading.Event) -> None:
        async def serve() -> None:
            server = await asyncio.start_server(self._connect, "127.0.0.1", 0)
            self._port = server.sockets[0].getsockname()[1]
            is_there.set()
            await server.serve_forever()

        asyncio.set_event_loop(self._loop)
        self._loop.run_until_complete(serve())

    async def _until(self, at: float) -> None:
        while (wait := max(at, self._silent_until) - self._loop.time()) > 0:
            # The line can get better meanwhile.
            await asyncio.sleep(min(wait, 0.25))

    async def _connect(self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        """The phone wants a connection to a server."""
        try:
            request = await reader.readuntil(b"\r\n\r\n")
            host, port = request.split(b" ")[1].decode().rsplit(":", 1)
            await self._until(self._loop.time() + 2 * self._delay)
            from_server, to_server = await asyncio.open_connection(host, int(port))
        except (OSError, EOFError, IndexError, ValueError):
            writer.transport.abort()
            return
        writer.write(b"HTTP/1.1 200 OK\r\n\r\n")
        connection = _Connection([writer, to_server])
        self._connections.add(connection)
        await asyncio.gather(
            self._carry(connection, reader, to_server),
            self._carry(connection, from_server, writer),
            return_exceptions=True,
        )
        self._connections.discard(connection)
        for one in connection.writers:
            one.close()

    async def _carry(
        self, connection: _Connection, reader: asyncio.StreamReader, writer: asyncio.StreamWriter
    ) -> None:
        """Brings what comes from one end to the other, until there is no more."""
        pieces: asyncio.Queue[tuple[float, bytes]] = asyncio.Queue(ON_THEIR_WAY)

        async def deliver() -> None:
            while True:
                at, piece = await pieces.get()
                await self._until(at)
                if connection.is_lost:
                    await self._never.wait()
                if not piece:
                    if writer.can_write_eof():
                        writer.write_eof()
                    return
                writer.write(piece)
                await writer.drain()

        delivering = asyncio.create_task(deliver())
        self._tasks.add(delivering)
        try:
            piece = b"."
            while piece:
                try:
                    piece = await reader.read(AT_ONCE_WHEN_SLOW if self._rate else AT_ONCE)
                except OSError:
                    piece = b""
                if connection.is_lost:
                    await self._never.wait()
                if self._rate:
                    self._free_at = max(self._loop.time(), self._free_at) + len(piece) / self._rate
                    await self._until(self._free_at)
                await pieces.put((self._loop.time() + self._delay, piece))
            await delivering
        finally:
            delivering.cancel()
            self._tasks.discard(delivering)
