# Contributing

The most useful help is to tell how DimmGlow behaves with your memory: open an issue with the
"My memory works / does not work" form.

## Changing the code

Install the Rust version of `rust-toolchain.toml` (rustup does it by itself), `cargo-nextest` and
`cargo-deny`, then run what the CI runs:

```text
cargo xtask verify
```

- Write the test first, and see it fail.
- `crates/dimmglow-core` has the protocol and no system code. Its tests use a simulated bus, so most
  changes need no memory with lighting.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org).
- A new dependency needs a reason in the pull request.

## Safety of the bus

A write to the wrong chip of the SMBus can leave a memory module unusable. These rules do not bend:

- no transfer outside the addresses 0x70 to 0x77: `Address` cannot hold another one;
- no write to a chip before it has shown the signature of an ENE controller;
- no setting for a controller whose name and registers are not known;
- no store in the memory of the chip except when the user asks for an effect: it wears out. The
  effects that the PC animates never do it;
- no `I2C_SLAVE_FORCE` on Linux.

## Adding a kit to the tested list

A kit goes in `TESTED`, in `crates/dimmglow-core/src/kit.rs`, and in the table of the README once
someone saw the lighting change as asked on real memory. Link the issue that says so.

## Code from other projects

Other projects are useful to learn how a controller works. Do not copy their code here, unless its
licence is compatible with GPL-3.0-or-later and the pull request says where it comes from.
