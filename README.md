# DimmGlow

Lighting of G.SKILL memory with ENE controllers, for Windows and Linux: no resident program for the
effects that the memory plays by itself, no endless log, no leaked handle.

> **Early development.** Only `dimmglow status` exists, on Windows. It shows the memory modules and
> their lighting controllers, and changes no setting.

DimmGlow is not affiliated with G.SKILL.

## Use

On Windows, install [PawnIO](https://pawnio.eu), then in a terminal opened as administrator:

```text
dimmglow status
```

## Safety

The bus that carries the lighting also carries the SPD and power management chips of the memory.
A write to one of those can leave a module unusable. DimmGlow therefore:

- only transfers with the addresses 0x70 to 0x77, which its types enforce;
- leaves the bus alone when the machine reports no G.SKILL memory;
- writes nothing to a chip that has not shown the signature of an ENE controller. Reading a register
  of such a chip then takes a write to its register pointer, which changes no setting;
- shares the bus with other hardware tools through the usual Windows mutex.

This comes without any warranty: see the licence.

## Build

```text
cargo build --release
cargo xtask verify
```

`cargo xtask verify` runs the checks of the CI. It needs `cargo-nextest` and `cargo-deny`.

With PawnIO and as administrator, `cargo test -p dimmglow-windows -- --ignored` also checks that the
real driver leaves no handle open.

## Licence

GPL-3.0-or-later. The PawnIO modules in `crates/dimmglow-windows/modules` keep their own licence,
LGPL-2.1-or-later. [OpenRGB](https://openrgb.org) documented the ENE registers; none of its code is
used here.
