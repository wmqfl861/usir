# SPDX-License-Identifier: AGPL-3.0-only
#
# Container image of the community directory (C6). Build it from the repository
# root, because the service compiles the generated error codes and constants of
# core/usir-types into itself:
#
#   docker build -f server/directory/Dockerfile -t usir-directory .
#
# Dockerfile.dockerignore next to this file limits the build context to the
# files the build reads.
#
# The service reads /etc/usir-directory/config.toml (or the path in
# USIR_DIRECTORY_CONFIG), takes a database URL that carries a password from
# USIR_DIRECTORY_DATABASE_URL, and logs to standard output only. It runs as the
# unprivileged user of the runtime image (uid 65532) and writes nothing to disk;
# the database migrations are compiled in and run at start-up. GET /health
# answers once it listens.
#
# Both base images are pinned by digest. The build image must carry the
# toolchain of rust-toolchain.toml, and the build stops if it does not. To update
# an image, look up the digest of the new tag and change tag and digest together.

FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS build

# The toolchain file is read only for this check. Kept out of the source tree,
# so that rustup does not try to install its extra components.
COPY server/directory/rust-toolchain.toml /tmp/rust-toolchain.toml
RUN channel="$(sed -n 's/^channel = "\(.*\)"$/\1/p' /tmp/rust-toolchain.toml)" \
    && if ! rustc --version | grep -q "^rustc ${channel} "; then \
        echo "the build image has $(rustc --version), rust-toolchain.toml wants ${channel}" >&2; \
        exit 1; \
    fi

# The same layout as the repository, so that the #[path] of src/lib.rs resolves.
WORKDIR /src/server/directory
COPY core/usir-types/src/error_codes.rs core/usir-types/src/constants.rs /src/core/usir-types/src/
COPY server/directory/Cargo.toml server/directory/Cargo.lock ./
COPY server/directory/migrations migrations
COPY server/directory/src src
# Behind a proxy that re-terminates TLS, the dev environment passes the proxy's
# CA bundle as the build secret build_ca (server/deploy/dev/compose.build-ca.yaml),
# and cargo trusts it instead of the system CAs; it stays out of the image.
# Without the secret the build is unchanged.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/server/directory/target \
    --mount=type=secret,id=build_ca \
    if [ -f /run/secrets/build_ca ]; then export CARGO_HTTP_CAINFO=/run/secrets/build_ca; fi \
    && cargo build --release --locked \
    && install -D -m 0755 target/release/usir-directory /out/usir-directory

# Debian 13 with glibc, libgcc and the CA certificates, which the platform
# verifier of rustls reads; no shell and no package manager.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /out/usir-directory /usr/local/bin/usir-directory
EXPOSE 8090
ENTRYPOINT ["/usr/local/bin/usir-directory"]
