# DimmGlow

Lighting of G.SKILL memory with ENE controllers, for Windows and Linux: no resident program for the
effects that the memory plays by itself, a small one without a window for those that the PC animates,
no endless log, no leaked handle.

> **Tried on one PC so far**: Windows 11 with the memory listed below. Windows 10, Linux, Intel and
> DDR4 have not been tried on real memory yet.

DimmGlow is not affiliated with G.SKILL.

## Install

Everything is in the [releases](https://github.com/quentingimenez/dimmglow/releases). `SHA256SUMS`,
next to the files, lets you check the download.

### Windows 10 and 11

1. Install [PawnIO](https://pawnio.eu) 2.2.0 or later.
2. Start `dimmglow-<version>-windows-x86_64-setup.exe`, then DimmGlow from the Start menu.

Windows may warn about an unknown publisher, and shows no icon when it asks for administrator rights,
because the programs are not signed. The installer can also add the `dimmglow` command to the
terminal, which has to be opened as administrator. Uninstalling removes everything, the effect that
starts at login included.

Once installed, DimmGlow opens without a question about administrator rights. The window has no such
rights: Windows starts a helper for it, through a scheduled task named `DimmGlow window`, which only
takes lighting settings. Any program of your account could ask it for such settings too: untick the
box in the installer to be asked each time instead. Windows also asks the other users of the PC.

The zip has the same programs without an installer: keep all three in the same folder. Windows then
asks each time the window opens.

Some anti-cheat programs are reported to refuse PawnIO: a stored effect stays without it, so PawnIO
can be removed once the lighting is set. The effects that the PC animates need it all the time.

### Linux, x86-64

| System | How |
|---|---|
| Debian 12, Ubuntu 22.04 and later | `sudo apt install ./dimmglow-<version>-linux-x86_64.deb` |
| Fedora | `sudo dnf install ./dimmglow-<version>-linux-x86_64.rpm` |
| openSUSE | `sudo zypper install --allow-unsigned-rpm ./dimmglow-<version>-linux-x86_64.rpm` |
| Arch and others | `chmod +x` the AppImage, then start it: it only has the window |
| Any, Alpine and NixOS included | The commands in the `.tar.gz`: they are static programs |

The packages have the window and the commands, and load the `i2c-dev` module of the kernel. With the
AppImage or the archive, load it with `sudo modprobe i2c-dev`. The driver of the bus, `i2c-piix4` for
AMD or `i2c-i801` for Intel, usually loads by itself. The AppImage uses the libraries of the desktop:
if it does not start, install `libxkbcommon-x11` and `polkit`.

Put `sudo` before the commands. Start the window without it: only its helper gets root rights, through
`pkexec`, which asks for a password.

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

On Windows, an icon next to the clock shows that it runs. A click opens the window, and its menu also
stops the effect, for the next logins too. With the zip, the icon only has the menu, to stop the
effect.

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
`cargo xtask package` makes the files of a release for the system it runs on. It needs
[Inno Setup 6](https://jrsoftware.org/isinfo.php) on Windows, `dpkg-deb`, `rpmbuild`, `mksquashfs` and
`curl` on Linux. See [CONTRIBUTING](CONTRIBUTING.md).

With PawnIO and as administrator, `cargo test -p dimmglow-windows -- --ignored` also checks that the
real driver leaves no handle open.

## Licence

GPL-3.0-or-later. The PawnIO modules in `crates/dimmglow-windows/modules` keep their own licence,
LGPL-2.1-or-later. Each download lists the libraries that the programs contain, with their licences.
[OpenRGB](https://openrgb.org) documented the ENE registers; none of its code is used here.
