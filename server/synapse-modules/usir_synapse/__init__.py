# SPDX-License-Identifier: AGPL-3.0-only
"""Synapse modules of U社.

``UsirModule`` is the single module entry. Sub-packages: ``common`` (shared parts, used
by all), ``auth``, ``relay`` and ``dm`` (WP1), ``community``, ``retention`` and
``media`` (WP2), ``governance`` and ``directory`` (WP10). They only talk to each other
through ``common``; see README.md and OWNERS.yaml.
"""

from usir_synapse.module import UsirModule

__all__ = ["UsirModule"]
