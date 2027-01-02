# SPDX-License-Identifier: AGPL-3.0-only
"""``usir_synapse.UsirModule``: the one Synapse module entry of U社.

homeserver.yaml::

    modules:
      - module: usir_synapse.UsirModule
        config:
          service_localpart: usir-service           # optional
          admin_api_base_url: http://127.0.0.1:8008 # optional, the local listener
          subpackages: [auth, relay, dm, community, retention, media, governance, directory]
          tunables: {}                              # deployment defaults of tunables
          admin_origins: []                         # extra origins of the admin UI
          client_address_header: X-Usir-Client-Address  # behind the ingress proxy only
          trusted_proxies: [172.30.0.10]            # the proxy's addresses or networks
          auth:                                     # one section per sub-package
            identity_key_path: /data/usir/identity.key   # see usir_synapse.auth.service
            email: {smtp_host: smtp.example.org, from: "U社 <codes@example.org>"}

Loading builds the shared ``ModuleContext`` and calls ``setup(ctx, section)`` of every
enabled sub-package. Start-up then continues in the background: migrations (main
process only), stored tunables, the service account (main process only: a new token, then
its exemption from Synapse's rate limits and the logout of its earlier devices, through
the admin API on the local listener, which may take a moment to come up), then each
sub-package's start:
``start()`` of the object its ``setup`` returned, if it has one, else the sub-package's
own ``start(ctx)``, if it has one. Until it finishes, /_usir requests wait; if it fails,
they answer 503 and the error is logged.
"""

from __future__ import annotations

import importlib
import logging
from types import ModuleType
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.beginnings import Beginnings
from usir_synapse.common.context import ModuleContext, UsirConfig, build_context, parse_config
from usir_synapse.common.lost_rooms import LostRooms
from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.older_messages import OlderMessages
from usir_synapse.common.reconnect import Reconnect
from usir_synapse.common.remote_files import RemoteFiles
from usir_synapse.common.service import HttpSender, set_up_service_account
from usir_synapse.common.state import StateStore
from usir_synapse.common.unstored import Unstored
from usir_synapse.common.visits import forget_visits
from usir_synapse.common.wakeups import Wakeups
from usir_synapse.common.withdrawals import Withdrawals

logger = logging.getLogger(__name__)


class UsirModule:
    def __init__(
        self,
        config: UsirConfig,
        api: ModuleApi,
        *,
        state: StateStore | None = None,
        http: HttpSender | None = None,
    ) -> None:
        self.ctx: ModuleContext = build_context(api, config, state=state, http=http)
        self._subpackages: list[tuple[str, ModuleType, Any]] = []
        for name in config.subpackages:
            sub = importlib.import_module(f"usir_synapse.{name}")
            part = sub.setup(self.ctx, config.sections.get(name, {}))
            self._subpackages.append((name, sub, part))
        self.ctx.tunables.set_config_overrides(config.tunables)
        self._beginnings = Beginnings(self.ctx)
        self._beginnings.install()
        self._lost_rooms = LostRooms(self.ctx)
        self._lost_rooms.install()
        forget_visits(self.ctx)
        self._wakeups = Wakeups(self.ctx)
        self._wakeups.install()
        self._reconnect = Reconnect(self.ctx)
        self._reconnect.install()
        self._unstored = Unstored(self.ctx, self._reconnect.database_failed)
        self._unstored.install()
        self._withdrawals = Withdrawals(self.ctx)
        self._withdrawals.install()
        self._older_messages = OlderMessages(self.ctx)
        self._older_messages.install()
        self._remote_files = RemoteFiles(self.ctx)
        self._remote_files.install()
        self.started = api.run_as_background_process("usir_start", self.start)

    @staticmethod
    def parse_config(config: dict[str, Any] | None) -> UsirConfig:
        return parse_config(config)

    def part(self, name: str) -> Any:
        """What the sub-package's ``setup`` returned (None for the shells)."""
        for sub_name, _, part in self._subpackages:
            if sub_name == name:
                return part
        raise KeyError(f"usir_synapse.{name} is not enabled")

    async def start(self) -> bool:
        """The background part of start-up; opens the request gate either way."""
        ctx = self.ctx
        try:
            if ctx.is_main_process:
                versions = await migrate(ctx.api, package_migrations())
                logger.info("usir_synapse schema versions: %s", versions)
                await self._lost_rooms.load()
            await ctx.tunables.load()
            if ctx.is_main_process:
                await ctx.service.ensure()
                await set_up_service_account(ctx.admin, ctx.service, ctx.api.sleep)
            for name, sub, part in self._subpackages:
                start = getattr(part, "start", None)
                if start is not None:
                    await start()
                elif (sub_start := getattr(sub, "start", None)) is not None:
                    await sub_start(ctx)
                else:
                    continue
                logger.debug("started usir_synapse.%s", name)
        except Exception:
            logger.critical("usir_synapse failed to start: /_usir answers 503", exc_info=True)
            ctx.gate.open(failed=True)
            return False
        ctx.gate.open()
        self._reconnect.start()
        self._withdrawals.start()
        names = ", ".join(name for name, _, _ in self._subpackages) or "common only"
        logger.info("usir_synapse started: %s", names)
        return True
