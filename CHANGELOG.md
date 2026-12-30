# Changelog

## 1.2.0

- On Windows, DimmGlow opens without a question about administrator rights once it is installed. The
  window no longer has these rights: only its helper does, which takes lighting settings and nothing
  else. The installer has a box to be asked each time instead.

The installer and the prompts were tried on Windows 11 in Windows Sandbox. The window found the
memory of a real PC through its helper.

## 1.1.0

- On Windows, an icon next to the clock while an effect that the PC animates plays. It opens the
  window and stops the effect.

The icon was tried on Windows 11 in Windows Sandbox, without G.SKILL memory.

## 1.0.0

- A window, `dimmglow-ui`, for the effects that the memory plays by itself: live preview, colours for
  each LED, brightness, and a choice of modules. In English and French, light and dark.
- The preview follows the steps, speeds and directions measured on a filmed F5-6000J3038F16G kit. Once
  the memory plays the effect, the window reads its step every second and glides to it.
- Effects that the PC animates, in the second tab of the window and with `dimmglow live`: continuous
  rainbow, continuous wave and moving gradient over all the modules, sound, processor temperature.
- The sound effect follows all the sound of the PC or a single program (Windows only).
- `dimmglow-live`, a program without a window, plays them. It only runs while such an effect plays,
  and can start again at each login (Windows only).
- On Linux, the window runs without root rights: a helper that only takes lighting settings has them.
- An installer for Windows, which also updates and removes DimmGlow, next to the zip.
- Packages with the window for Debian, Ubuntu, Fedora and openSUSE, and an AppImage for others.
- `dimmglow live stop` also works once the G.SKILL memory is gone.

Tried on real memory: F5-6000J3038F16G on Windows 11 with an AMD X670E motherboard. Windows 10,
Linux, Intel and DDR4 have not been tried on real memory yet.

## 0.1.0

First version: the command line, for the effects that the memory plays by itself.

- `dimmglow status` shows the memory modules and their lighting controllers.
- `dimmglow chip` plays one of 15 effects, with its colours, speed and direction.
- `dimmglow off` turns the lighting off.
- Settings are stored in the memory, so no program stays open. `--temporary` avoids it.
- Windows 10 and 11 with PawnIO, and Linux with the drivers of the kernel.

Tried on real memory: F5-6000J3038F16G on Windows 11 with an AMD X670E motherboard. Windows 10,
Linux, Intel and DDR4 have not been tried on real memory yet.
