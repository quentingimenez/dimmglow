# Rust of rust-toolchain.toml, tools of the CI workflows.
FROM rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85

# For `cargo xtask package`.
RUN apt-get update \
    && apt-get install -y --no-install-recommends desktop-file-utils rpm squashfs-tools xvfb \
        libegl1 libgl1 libgl1-mesa-dri libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 xauth \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add rustfmt clippy \
    && rustup toolchain install nightly-2026-12-15 --profile minimal
RUN cargo install --locked \
        cargo-nextest@0.9.154 \
        cargo-deny@0.22.3 \
        cargo-mutants@27.1.0 \
        cargo-fuzz@0.13.2 \
    && rm -rf /usr/local/cargo/registry /usr/local/cargo/git
