# Changelog

## Unreleased

- A window, `dimmglow-ui`, for the effects that the memory plays by itself: live preview, colours for
  each LED, brightness, and a choice of modules. In English and French, light and dark.
- The preview follows the steps, speeds and directions measured on a filmed F5-6000J3038F16G kit. Once
  the memory plays the effect, the window reads its step every second and glides to it.
- On Linux, the window runs without root rights: a helper that only takes lighting settings has them.

## 0.1.0

First version: the command line, for the effects that the memory plays by itself.

- `dimmglow status` shows the memory modules and their lighting controllers.
- `dimmglow chip` plays one of 15 effects, with its colours, speed and direction.
- `dimmglow off` turns the lighting off.
- Settings are stored in the memory, so no program stays open. `--temporary` avoids it.
- Windows 10 and 11 with PawnIO, and Linux with the drivers of the kernel.

Tried on real memory: F5-6000J3038F16G on Windows 11 with an AMD X670E motherboard. Windows 10,
Linux, Intel and DDR4 have not been tried on real memory yet.
