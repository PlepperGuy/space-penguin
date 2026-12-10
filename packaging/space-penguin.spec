%global debug_package %{nil}

Name:           space-penguin
Version:        %{pkg_version}
Release:        1%{?dist}
Summary:        Space Penguin — Unofficial Linux onboard configurator for Flydigi controllers (CLI + GUI)
License:        MIT
URL:            https://github.com/PlepperGuy/space-penguin
Requires:       libusbx
Requires:       systemd-libs
Recommends:     libglvnd-glx
Recommends:     libxkbcommon
Recommends:     libxkbcommon-x11
Recommends:     wayland-libs-client

%description
Space Penguin is an unofficial Linux-first onboard memory configurator (CLI + GUI)
for Flydigi controllers (Vader 4 Pro, Apex 4, Direwolf 4). Reads and writes all 4 onboard flash
slots, curves, macros, gyro-to-stick, RGB lighting, screen artwork, and hardware settings.

%install
rm -rf %{buildroot}
install -Dm755 %{src_dir}/target/release/spacepenguin %{buildroot}%{_bindir}/spacepenguin
install -Dm755 %{src_dir}/target/release/spacepenguin-gui %{buildroot}%{_bindir}/spacepenguin-gui
install -Dm644 %{src_dir}/udev/99-space-penguin.rules %{buildroot}/usr/lib/udev/rules.d/99-space-penguin.rules
install -Dm644 %{src_dir}/packaging/space-penguin.desktop %{buildroot}%{_datadir}/applications/space-penguin.desktop
install -Dm644 %{src_dir}/packaging/space-penguin.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/space-penguin.svg
install -Dm644 %{src_dir}/README.md %{buildroot}%{_docdir}/%{name}/README.md
install -Dm644 %{src_dir}/LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE

%post
if command -v udevadm >/dev/null 2>&1; then
  udevadm control --reload-rules >/dev/null 2>&1 || :
  udevadm trigger >/dev/null 2>&1 || :
fi

%postun
if command -v udevadm >/dev/null 2>&1; then
  udevadm control --reload-rules >/dev/null 2>&1 || :
fi

%files
%license %{_licensedir}/%{name}/LICENSE
%doc %{_docdir}/%{name}/README.md
%{_bindir}/spacepenguin
%{_bindir}/spacepenguin-gui
/usr/lib/udev/rules.d/99-space-penguin.rules
%{_datadir}/applications/space-penguin.desktop
%{_datadir}/icons/hicolor/scalable/apps/space-penguin.svg
