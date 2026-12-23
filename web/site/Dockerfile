# SPDX-License-Identifier: AGPL-3.0-only
#
# What builds the website on the official server (server/deploy/install.sh
# --site-domain, docs/adr/0025-official-website.md): Node with this directory and the
# packages that the build needs, no others. bin/publish-site of an installed server runs
# it, without network and as nobody, each time that the pages change:
#
#   docker build -f web/site/Dockerfile -t usir-site web
#   docker run --rm --network none --read-only --user 65534:65534 \
#     -v <a directory of that user's>:/out usir-site
#
# The pages are then in /out/site. What the build is for comes from the environment
# (README.md, "构建"). Dockerfile.dockerignore next to this file limits the build context
# to the files that go in. Behind a proxy that re-terminates TLS, the build secret
# build_ca is the proxy's CA bundle, as for web/admin/Dockerfile, which also says how the
# base image is chosen.

FROM node:26.15.0-trixie-slim@sha256:d1bc497dd8ceb2b022365a924f667bca16d1cfe64079911ede70f426a8346818

# The same layout as the repository, so that ../../shared/ resolves.
WORKDIR /src/site
COPY site/.nvmrc site/package.json site/package-lock.json ./
RUN want="v$(cat .nvmrc)" \
    && if [ "$(node --version)" != "${want}" ]; then \
        echo "the build image has Node $(node --version), .nvmrc wants ${want}" >&2; \
        exit 1; \
    fi

# No package of the lockfile needs its install script on Linux, so none runs.
RUN --mount=type=cache,target=/root/.npm \
    --mount=type=secret,id=build_ca \
    if [ -f /run/secrets/build_ca ]; then export npm_config_cafile=/run/secrets/build_ca; fi \
    && npm ci --omit=dev --ignore-scripts --no-audit --no-fund

COPY shared/constants.ts shared/error_codes.ts shared/icon.svg /src/shared/
COPY site/content content
COPY site/src src
COPY site/tools tools
# Whoever runs it reads the source, however tight the modes were where it came from.
RUN chmod -R a+rX /src/shared content src tools .nvmrc package.json package-lock.json

USER 65534:65534
CMD ["node", "tools/build.ts", "/out/site"]
