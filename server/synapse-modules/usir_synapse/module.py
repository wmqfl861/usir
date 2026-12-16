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
          auth: {}                                  # one section per sub-package

Loading builds the shared ``ModuleContext`` and calls ``setup`` of every enabled
sub-package. Start-up then continues in the background: migrations and the service
account (main process only), stored tunables, each sub-package's ``start``. Until it
finishes, /_usir requests wait; if it fails, they answer 503 and the error is logged.
"""

from __future__ import annotations

import importlib
import logging
from types import ModuleType
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.context import ModuleContext, UsirConfig, build_context, parse_config
from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.service import HttpSender
from usir_synapse.common.state import StateStore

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
        self._subpackages: list[tuple[str, ModuleType]] = []
        for name in config.subpackages:
            sub = importlib.import_module(f"usir_synapse.{name}")
            sub.setup(self.ctx, config.sections.get(name, {}))
            self._subpackages.append((name, sub))
        self.ctx.tunables.set_config_overrides(config.tunables)
        self.ctx.service.register_callbacks()
        self.started = api.run_as_background_process("usir_start", self.start)

    @staticmethod
    def parse_config(config: dict[str, Any] | None) -> UsirConfig:
        return parse_config(config)

    async def start(self) -> bool:
        """The background part of start-up; opens the request gate either way."""
        ctx = self.ctx
        try:
            if ctx.is_main_process:
                versions = await migrate(ctx.api, package_migrations())
                logger.info("usir_synapse schema versions: %s", versions)
            await ctx.tunables.load()
            if ctx.is_main_process:
                await ctx.service.ensure()
            for name, sub in self._subpackages:
                start = getattr(sub, "start", None)
                if start is not None:
                    await start(ctx)
                    logger.debug("started usir_synapse.%s", name)
        except Exception:
            logger.critical("usir_synapse failed to start: /_usir answers 503", exc_info=True)
            ctx.gate.open(failed=True)
            return False
        ctx.gate.open()
        names = ", ".join(name for name, _ in self._subpackages) or "common only"
        logger.info("usir_synapse started: %s", names)
        return True
