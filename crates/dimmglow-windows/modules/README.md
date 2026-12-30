# PawnIO modules

`SmbusPIIX4.bin` (AMD) and `SmbusI801.bin` (Intel) reach the memory, `AMDFamily17.bin` and
`IntelMSR.bin` the temperature of the processor. They are unmodified, signed modules from
[PawnIO.Modules 0.2.12](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12), under
LGPL-2.1-or-later (see `COPYING.LGPL-2.1`). Their source is the `.p` file of the same name
in that tag. The PawnIO driver checks their signature when it loads them.

The release archive has the SHA-256
`09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d`.
