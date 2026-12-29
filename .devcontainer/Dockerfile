# Rust of rust-toolchain.toml, tools of the CI workflows.
FROM rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85

RUN rustup component add rustfmt clippy \
    && rustup toolchain install nightly-2026-12-15 --profile minimal
RUN cargo install --locked \
        cargo-nextest@0.9.154 \
        cargo-deny@0.22.3 \
        cargo-mutants@27.1.0 \
        cargo-fuzz@0.13.2 \
    && rm -rf /usr/local/cargo/registry /usr/local/cargo/git
