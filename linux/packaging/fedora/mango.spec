%global debug_package %{nil}
%global _build_id_links none

Name:           mango-os
Version:        %{?mango_version}%{!?mango_version:0.0.0}
Release:        1%{?dist}
Summary:        Mango OS, a macOS-style desktop
License:        MIT
# the old name: `dnf upgrade` moves existing installs over
Obsoletes:      pearui < %{version}-%{release}
Provides:       pearui = %{version}-%{release}
URL:            https://github.com/guruswarupa/MangoUI
Source0:        mango-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  gtk4-layer-shell-devel
BuildRequires:  vte291-gtk4-devel
BuildRequires:  wayland-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  mesa-libEGL-devel
BuildRequires:  mesa-libGLES-devel
BuildRequires:  mesa-libgbm-devel
BuildRequires:  libinput-devel
BuildRequires:  libseat-devel
BuildRequires:  libdrm-devel
BuildRequires:  systemd-devel
BuildRequires:  polkit-devel

# Everything the desktop uses is a requirement, so installing Mango OS is enough to use it.
Requires:       gtk4
Requires:       gtk4-layer-shell
Requires:       vte291-gtk4
Requires:       cage
Requires:       sway
Requires:       greetd
Requires:       plymouth
Requires:       plymouth-scripts
Recommends:     xwayland-satellite
Requires:       dbus-daemon
Requires:       libxkbcommon
Requires:       mesa-libEGL
Requires:       mesa-libGLES
Requires:       librsvg2
Requires:       pciutils
Requires:       wl-clipboard
Requires:       playerctl
Requires:       brightnessctl
Requires:       grim
Requires:       slurp
Requires:       pipewire-pulseaudio
Requires:       wireplumber
Requires:       NetworkManager
Requires:       bluez
Requires:       curl
Requires:       zip
Requires:       unzip
Requires:       bsdtar
Requires:       polkit
Requires:       xdg-desktop-portal-gtk
Requires:       udisks2
Requires:       poppler-utils
Requires:       gstreamer1-plugins-base
Requires:       gstreamer1-plugins-good
Recommends:     gstreamer1-libav
Requires:       rsms-inter-fonts
Requires:       google-noto-sans-fonts
Requires:       google-noto-sans-cjk-fonts
Requires:       google-noto-color-emoji-fonts
Requires:       google-noto-sans-devanagari-fonts
Requires:       google-noto-sans-hebrew-fonts
Requires:       papirus-icon-theme
Requires:       adwaita-icon-theme
Requires:       adwaita-cursor-theme

%description
A Wayland desktop with its own compositor, a menu bar, a Dock with window
previews, All Apps, Finder, Terminal, Control Center, notifications, Stage
Manager and system settings. Choose "Mango OS" at the login screen.

%prep
%autosetup -n mango-%{version}

%build
cd linux
cargo build --release --workspace

%install
sh linux/packaging/stage.sh %{buildroot}

%post
/usr/lib/mango/migrate system || :

%files
%license LICENSE
%{_bindir}/mango-*
%{_bindir}/mango-session
%{_bindir}/mango-boot-setup
%{_datadir}/plymouth/themes/mango/
%{_prefix}/lib/mango/
%{_datadir}/mango/
%{_datadir}/fonts/mango/
%{_datadir}/wayland-sessions/mango.desktop
%{_datadir}/applications/org.mango.terminal.desktop
%{_datadir}/applications/org.mango.preview.desktop
%{_datadir}/applications/org.mango.player.desktop
%{_datadir}/applications/mango-mimeapps.list
%{_datadir}/xdg-desktop-portal/mango-portals.conf
%{_datadir}/doc/mango/

%changelog
* Mon Dec 22 2025 Mango OS <https://github.com/guruswarupa/MangoUI> - 0.0.0-1
- Packaged by the release workflow.
