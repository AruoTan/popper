FROM aruowis-dev-base:latest

ARG NODE_VERSION=22.22.0
ARG RUST_VERSION=1.97.1
ARG PNPM_VERSION=11.7.0

USER root
RUN arch="$(dpkg --print-architecture)" \
    && case "$arch" in \
        amd64) node_arch="x64" ;; \
        arm64) node_arch="arm64" ;; \
        *) echo "Unsupported arch: $arch" >&2; exit 1 ;; \
    esac \
    && curl -fsSL "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-${node_arch}.tar.gz" \
        | tar -xz -C /usr/local --strip-components=1 \
    && npm install --global "pnpm@${PNPM_VERSION}"

ENV CARGO_HOME=/home/dev/.cargo \
    RUSTUP_HOME=/home/dev/.rustup \
    PATH=/home/dev/.cargo/bin:${PATH}

USER dev
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/popper-rustup.sh \
    && sh /tmp/popper-rustup.sh -y --profile minimal --no-modify-path \
        --default-toolchain ${RUST_VERSION} --component rustfmt --component rust-src \
    && rm /tmp/popper-rustup.sh \
    && mkdir -p /home/dev/.cache/popper

WORKDIR /workspaces/popper
