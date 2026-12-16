# SPDX-License-Identifier: AGPL-3.0-only
#
# The Synapse image of a U社 server: the official image of the Synapse version
# the modules are tested with (server/synapse-modules/requirements-dev.txt),
# plus the usir_synapse package and the pages of the backend. install.sh builds
# it from a context that holds this file, a copy of
# server/synapse-modules/usir_synapse and admin-ui, the build of web/admin
# (web/admin/Dockerfile), nothing else, so the development login
# (usir_synapse_dev) cannot get in; the last step checks that anyway. The base
# image is pinned by digest, like in the dev environment.
FROM matrixdotorg/synapse:v1.167.0@sha256:f71842bcef5d2b5e233944500f60ac1e11220425dccb125f8e1212ec25e3138a

ARG USIR_REVISION=unknown
LABEL org.opencontainers.image.title="U社 Synapse" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.revision="${USIR_REVISION}"

# The pages of the backend: governance serves them at <public_baseurl>admin/ (its
# option admin_ui_dir) and does not start without their index.html.
COPY admin-ui /usr/local/share/usir/admin
RUN test -f /usr/local/share/usir/admin/index.html

# The package needs nothing beyond Synapse's own dependencies. A .pth file puts
# it on Python's path, so that pip and a build backend are not needed.
COPY usir_synapse /usr/local/lib/usir/usir_synapse
RUN python -c "import pathlib, sysconfig; pathlib.Path(sysconfig.get_paths()['purelib'], 'usir.pth').write_text('/usr/local/lib/usir\n')" \
 && python -m compileall -q /usr/local/lib/usir \
 && printf '#!/bin/sh\nexec python -m usir_synapse.auth.admin_cli "$@"\n' >/usr/local/bin/usir-admin \
 && chmod 0755 /usr/local/bin/usir-admin \
 && python -c "import importlib.util as u, usir_synapse; assert u.find_spec('usir_synapse_dev') is None, 'usir_synapse_dev must not be in a release image'"
