# SPDX-License-Identifier: AGPL-3.0-only
"""Development-only Synapse module of U社: a login endpoint that skips verification.

Only for development and test environments. It never goes into release images,
and it refuses to load unless the server name is under the development domain.
"""

from usir_synapse_dev.module import DevLoginModule

__all__ = ["DevLoginModule"]
