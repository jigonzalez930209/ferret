Name:           ferret-rs
Version:        0.19.5
Release:        1%{?dist}
Summary:        A fast, native file explorer built in Rust
License:        MIT OR Apache-2.0
URL:            https://jigonzalez930209.github.io/ferret/
# Prebuilt binary from the official release (no Rust toolchain needed on COPR).
Source0:        https://github.com/jigonzalez930209/ferret/releases/download/v%{version}/ferret-rs-%{version}-linux-x86_64.tar.gz
ExclusiveArch:  x86_64
AutoReqProv:    no
Requires:       libxkbcommon-x11 mesa-libGL
Recommends:     ffmpeg-free

%description
Ferret is a fast, native cross-platform file explorer with list, grid, Miller columns,
disk usage maps, previews, plugins, and a built-in copier.

%prep
%setup -q -n ferret-rs-%{version}-linux-x86_64

%install
mkdir -p %{buildroot}%{_prefix}
cp -a bin share %{buildroot}%{_prefix}/
chmod 755 %{buildroot}%{_bindir}/ferret-rs

%files
%{_bindir}/ferret-rs
%{_datadir}/*

%changelog
* Mon Dec 21 2026 Ferret contributors - 0.19.5-1
- Packaged from upstream release
