# DimmGlow

Lighting of G.SKILL memory with ENE controllers, for Windows and Linux: no resident program for the
effects that the memory plays by itself, a small one without a window for those that the PC animates,
no endless log, no leaked handle.

> **Early development.** The Linux side has not been tried on real memory yet.

DimmGlow is not affiliated with G.SKILL.

## Install

Download the archive for your system from the
[releases](https://github.com/quentingimenez/dimmglow/releases) and unpack it: there is no installer.
`SHA256SUMS`, next to the archives, lets you check the download.

**Windows 10 and 11.** Install [PawnIO](https://pawnio.eu) 2.2.0 or later. Keep the three
programs in the same folder. Start `dimmglow-ui.exe` for the window, or open the terminal as administrator for the commands. Windows may warn about an
unknown publisher, because the program is not signed. Some anti-cheat programs are reported to
refuse PawnIO: a stored effect stays without it, so PawnIO can be removed once the lighting is set.
The effects that the PC animates need it all the time.

**Linux, x86-64.** The commands do not depend on the distribution: their program is static. Load the
`i2c-dev` module with `sudo modprobe i2c-dev`, and put `sudo` before the commands. The driver of the
bus, `i2c-piix4` for AMD or `i2c-i801` for Intel, usually loads by itself. The window has no package
yet: `cargo build --release -p dimmglow-ui -p dimmglow-live` makes it. Start it without `sudo`: only its helper gets
root rights, through `pkexec`.

## Use

The window shows a preview: nothing changes before a click on *Try*, which the memory forgets without
power, or on *Save*, which stores the effect in the memory. It speaks English and French.

The commands do the same:

```text
dimmglow status
dimmglow chip static ff0000
dimmglow chip rainbow --speed slow --reverse
dimmglow off
```

`dimmglow status` changes no setting. The other commands store the effect in the memory, which then
plays it by itself. Add `--temporary` to try an effect without storing it, and `--only 0x70` to
change a single module.

### Effects animated by the PC

The second tab of the window, or `dimmglow live`, plays effects that the memory does not have:

```text
dimmglow live rainbow --speed slow
dimmglow live gradient 1f3bff ff2a00
dimmglow live audio --app spotify.exe
dimmglow live temperature
dimmglow live status
dimmglow live stop
```

- **Continuous rainbow, continuous wave and moving gradient** go through all the modules as one.
- **Sound** follows all the sound of the PC or a single program, which `dimmglow live apps` lists. It
  only reads how loud they are: the sound is neither recorded nor sent. Windows only for now.
- **Temperature** goes from one colour to the other as the processor gets warmer.

A small program without a window, `dimmglow-live`, sends the colours up to 15 times per second. It
only runs while such an effect plays: `dimmglow live stop`, or any effect that the memory plays by
itself, ends it. It stores nothing in the memory, which goes back to its own effect. When another
program keeps taking the lighting back, it leaves and says so.

On Windows, `--at-login`, or the box in the window, starts the effect again at each login, through a
scheduled task named `DimmGlow`. The program, its settings and its log of 256 KB at most are in
`%ProgramFiles%\DimmGlow\live`, and in `/var/lib/dimmglow` on Linux. `dimmglow live stop` removes the
task and the copy of the program.

Close any other program that controls the lighting of the memory: DimmGlow says when a setting did
not stay, and then stores nothing.

## Tested memory

| Part number | Controller | LEDs | System |
|---|---|---|---|
| F5-6000J3038F16G | AUDA0-E6K5-0101 | 8 | Windows 11, AMD X670E |

For any other memory, DimmGlow asks for `--accept-untested` before it changes the lighting. Start
with `--only 0x70 --temporary`, which the window proposes by itself, then
[tell how it went](https://github.com/quentingimenez/dimmglow/issues/new?template=memory.yml).

## Safety

The bus that carries the lighting also carries the SPD and power management chips of the memory.
A write to one of those can leave a module unusable. DimmGlow therefore:

- only transfers with the addresses 0x70 to 0x77, which its types enforce;
- leaves the bus alone when the machine reports no G.SKILL memory;
- writes nothing to a chip that has not shown the signature of an ENE controller. Reading a register
  of such a chip then takes a write to its register pointer, which changes no setting;
- only changes the lighting of controllers that it knows by name, and reads the settings back before
  it stores them;
- shares the bus with other hardware tools through the usual Windows mutex. Linux has no such
  convention: there, only DimmGlow itself and the drivers of the kernel are kept apart.

This comes without any warranty: see the licence.

## Build

```text
cargo build --release
cargo run -p dimmglow-ui --example demo
cargo xtask verify
```

The demo is the window with simulated memory: it needs neither the hardware nor any rights.
`cargo xtask verify` runs the checks of the CI. It needs `cargo-nextest` and `cargo-deny`.
`cargo xtask package` makes the archive of a release. See [CONTRIBUTING](CONTRIBUTING.md).

With PawnIO and as administrator, `cargo test -p dimmglow-windows -- --ignored` also checks that the
real driver leaves no handle open.

## Licence

GPL-3.0-or-later. The PawnIO modules in `crates/dimmglow-windows/modules` keep their own licence,
LGPL-2.1-or-later. The archives list the libraries that the program contains, with their licences.
[OpenRGB](https://openrgb.org) documented the ENE registers; none of its code is
used here.
