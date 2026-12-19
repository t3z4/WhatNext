Name:           whatnext
Version:        @VERSION@
Release:        1
Summary:        WhatNext, a fast native WhatsApp client
License:        MIT
BuildArch:      @ARCH@
URL:            https://github.com/t3z4/WhatNext
# The package was named whatNext before the lowercase rename;
# obsolete it so an upgrade replaces the old package instead
# of installing beside it.
Obsoletes:      whatNext < @VERSION@
Provides:       whatNext = @VERSION@

%description
A native WhatsApp desktop client written in Rust. Every
feature is built into the app itself: chats, calls, media,
communities, and channels, with no web content rendered.

%install
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/512x512/apps
mkdir -p %{buildroot}/usr/share/licenses/whatnext/dicts
cp @STAGE@/usr/bin/whatnext %{buildroot}/usr/bin/whatnext
cp @STAGE@/usr/share/applications/whatNext.desktop %{buildroot}/usr/share/applications/whatNext.desktop
cp @STAGE@/usr/share/icons/hicolor/512x512/apps/whatNext.png %{buildroot}/usr/share/icons/hicolor/512x512/apps/whatNext.png
cp @STAGE@/usr/share/licenses/whatnext/dicts/NOTICE.md %{buildroot}/usr/share/licenses/whatnext/dicts/NOTICE.md
cp @STAGE@/usr/share/licenses/whatnext/dicts/README-en_US.txt %{buildroot}/usr/share/licenses/whatnext/dicts/README-en_US.txt
cp @STAGE@/usr/share/licenses/whatnext/dicts/LICENSE-id_ID %{buildroot}/usr/share/licenses/whatnext/dicts/LICENSE-id_ID

%files
/usr/bin/whatnext
/usr/share/applications/whatNext.desktop
/usr/share/icons/hicolor/512x512/apps/whatNext.png
/usr/share/licenses/whatnext/dicts/NOTICE.md
/usr/share/licenses/whatnext/dicts/README-en_US.txt
/usr/share/licenses/whatnext/dicts/LICENSE-id_ID
