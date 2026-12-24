# SPDX-License-Identifier: AGPL-3.0-only
#
# The pages of the governance backend, built: the files that
# usir_synapse.governance.console serves at /admin/ when the module's governance
# config sets admin_ui_dir. Build it from web/, because the pages use the generated
# constants of web/shared/:
#
#   docker build -f web/admin/Dockerfile -t usir-admin-ui web
#
# Dockerfile.dockerignore next to this file limits the build context to the files the
# build reads, so node_modules/, dist/ and the tests stay out. The result is /dist in a
# busybox image, whose shell copies it into a volume for Synapse to mount read-only
# (the dev environment does that); nothing in the image runs as a service.
#
# Behind a proxy that re-terminates TLS, the dev environment passes the proxy's CA
# bundle as the build secret build_ca (server/deploy/dev/compose.build-ca.yaml), and npm
# trusts it instead of its own list; it stays out of the image. Without the secret the
# build is unchanged.
#
# Both base images are pinned by digest. The build image must carry the Node version of
# .nvmrc, which CI uses too, and the build stops if it does not. To update an image,
# look up the digest of the new tag and change tag and digest together.

FROM node:26.15.0-trixie-slim@sha256:d1bc497dd8ceb2b022365a924f667bca16d1cfe64079911ede70f426a8346818 AS build

# The same layout as the repository, so that ../../shared/ resolves.
WORKDIR /src/admin
COPY admin/.nvmrc admin/package.json admin/package-lock.json ./
RUN want="v$(cat .nvmrc)" \
    && if [ "$(node --version)" != "${want}" ]; then \
        echo "the build image has Node $(node --version), .nvmrc wants ${want}" >&2; \
        exit 1; \
    fi

# No package of the lockfile needs its install script on Linux (only fsevents has one,
# for macOS), so none runs.
RUN --mount=type=cache,target=/root/.npm \
    --mount=type=secret,id=build_ca \
    if [ -f /run/secrets/build_ca ]; then export npm_config_cafile=/run/secrets/build_ca; fi \
    && npm ci --ignore-scripts --no-audit --no-fund

COPY shared/constants.ts shared/error_codes.ts shared/icon.svg /src/shared/
COPY admin/index.html admin/tsconfig.json admin/vite.config.ts ./
COPY admin/src src
RUN npm run build

FROM busybox:1.38.0@sha256:850f8d5ddea5167d5818f023fbbf809d9dcffc9d3c844e597e26b27b401ab7d5
COPY --from=build /src/admin/dist /dist
