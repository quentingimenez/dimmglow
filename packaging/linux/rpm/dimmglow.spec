# `cargo xtask package` gives `version`, and `tree`: the files, already built.
Name: dimmglow
Version: %{version}
Release: 1
Summary: Lighting of G.SKILL memory
License: GPL-3.0-or-later
URL: https://github.com/quentingimenez/dimmglow
BuildArch: x86_64
# The window opens these by itself, so rpm does not see them. The names are the same on Fedora and
# openSUSE, unlike those of the packages.
Requires: libEGL.so.1()(64bit)
Requires: libGL.so.1()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)
Requires: libwayland-client.so.0()(64bit)
Requires: libwayland-cursor.so.0()(64bit)
Requires: libwayland-egl.so.1()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: /usr/bin/pkexec
Requires: /usr/bin/xdg-open

%description
Chooses the effects and the colours of G.SKILL memory with ENE controllers, in a window or with
commands. DimmGlow is not affiliated with G.SKILL.

%install
cp -a %{tree}/. %{buildroot}/

%pre
# An effect that the PC animates would keep the old program running.
if [ "$1" -gt 1 ]; then
    dimmglow live stop >/dev/null 2>&1 || :
fi

%post
# At once, without waiting for the next start. A container has no modules.
modprobe i2c-dev 2>/dev/null || :

%preun
if [ "$1" -eq 0 ]; then
    dimmglow live stop >/dev/null 2>&1 || :
fi

%postun
if [ "$1" -eq 0 ]; then
    rm -rf /var/lib/dimmglow
fi

%files
/usr/bin/dimmglow
/usr/bin/dimmglow-live
/usr/bin/dimmglow-ui
/usr/lib/modules-load.d/dimmglow.conf
/usr/share/applications/dimmglow.desktop
/usr/share/doc/dimmglow
/usr/share/icons/hicolor/scalable/apps/dimmglow.svg
/usr/share/polkit-1/actions/io.github.quentingimenez.dimmglow.policy
