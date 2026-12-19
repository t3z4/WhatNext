# Installing WhatNext

Every release publishes its assets on the
[Releases](https://github.com/t3z4/WhatNext/releases) page,
together with `SHA256SUMS` and its signature
`SHA256SUMS.sig`. The steps below download from the latest
release. Windows ships only the installer
(`whatnext-Setup.exe`). macOS (Apple silicon) ships a disk
image (`whatnext-macos-arm64.dmg`) and a bare binary
(`whatnext-macos-arm64`). Linux (x86_64) ships an RPM
(`whatnext-linux-x86_64.rpm`), a `.deb`
(`whatnext_<version>_amd64.deb`), an AppImage
(`whatnext-linux-x86_64.AppImage`), and a bare binary
(`whatnext-linux-x86_64`). Linux (arm64) ships the bare
binary `whatnext-linux-arm64`, which is also the asset
the in-app updater downloads on that platform. Arch
Linux builds from the
`PKGBUILD` in this repository. Each release also carries
legacy `whatNext-*` aliases, byte-identical duplicates of
the `whatnext-*` assets covered by the same `SHA256SUMS`,
so clients on the previous release and older, whose updater
looks up the legacy names, keep updating; new installs use
the lowercase names above.

Since 0.3.0 the shipped app is the GPUI build: the interface
migrated from egui to GPUI under the same `whatnext` name.
Upgrading from an egui release needs a fresh pairing. The
GPUI app keeps its own account slots and does not adopt the
egui session or read the egui archive, so link the account
again with the QR code or pairing code on first launch.

## Verify a download

The one-line RPM installer and the in-app updater verify
the checksum and signature for you. For a manual download,
fetch `SHA256SUMS` from the same release and compare the
hash of the file you downloaded with the line for that
file. On Linux:

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

On macOS, use `shasum -a 256 <file>`; on Windows, use
`certutil -hashfile <file> SHA256`. A mismatch means the
download is incomplete or altered: download it again and
do not install the mismatched file.

## Linux (RPM)

One line, using the install script. It downloads the latest
release, verifies its checksum and signature, and installs,
updates, or repairs WhatNext in place:

```sh
curl -fsSL https://github.com/t3z4/WhatNext/releases/latest/download/install.sh | sh
```

Or download `whatnext-linux-x86_64.rpm` from
[Releases](https://github.com/t3z4/WhatNext/releases) and
install it yourself:

```sh
sudo dnf install ./whatnext-linux-x86_64.rpm
```

## Linux (Debian and Ubuntu)

Download the `.deb` for the release
(`whatnext_<version>_amd64.deb`, where `<version>` is the
release version) from
[Releases](https://github.com/t3z4/WhatNext/releases) and
install it yourself:

```sh
sudo apt install ./whatnext_<version>_amd64.deb
```

To update, download the newer `.deb` and install it the
same way, or let the in-app updater handle it.

## Linux (Arch)

Arch is not a release asset yet. Build the package from
the `PKGBUILD` in this repository:

```sh
git clone https://github.com/t3z4/WhatNext.git
cd WhatNext/packaging/arch
makepkg -si
```

That builds WhatNext from source and installs it with
pacman, including the desktop entry and icon. The
AppImage above also runs on Arch as-is.

## Linux (AppImage)

Download the AppImage, make it executable, and run it.
No installation and no administrator rights needed:

```sh
curl -LO https://github.com/t3z4/WhatNext/releases/latest/download/whatnext-linux-x86_64.AppImage
chmod +x whatnext-linux-x86_64.AppImage
./whatnext-linux-x86_64.AppImage
```

To update, download the new AppImage the same way and
replace the old file, or let the in-app updater handle it.

## Linux and macOS (bare binary)

The bare binary (`whatnext-linux-x86_64` on Linux
x86_64, `whatnext-linux-arm64` on Linux arm64,
`whatnext-macos-arm64` on macOS) is the app with no
installer and no desktop integration. Download it, make
it executable, and run it:

```sh
chmod +x whatnext-linux-x86_64
./whatnext-linux-x86_64
```

Use the same two commands with `whatnext-linux-arm64` on
Linux arm64 and `whatnext-macos-arm64` on macOS. The packaged options above are the better default:
they add the desktop entry or app bundle and update
through the normal path.

## Windows

Download `whatnext-Setup.exe` from
[Releases](https://github.com/t3z4/WhatNext/releases) and
run it. It installs per user, no administrator rights
needed, and adds a Start menu shortcut. Run it again to
update or repair. The in-app updater does the same thing:
it downloads and verifies `whatnext-Setup.exe`, then launches
it and closes WhatNext while the installer runs.

## macOS (Apple Silicon)

Download `whatnext-macos-arm64.dmg` from
[Releases](https://github.com/t3z4/WhatNext/releases),
open it, and drag WhatNext into Applications. The macOS
build is arm64 only; there is no Intel build.

The macOS build is not signed or notarized, so Gatekeeper
can block the first launch with a warning that the app
cannot be verified. If that happens, right-click (or
Control-click) WhatNext in Applications and choose Open,
then confirm; or allow it under System Settings, Privacy
and Security. Verify the download against `SHA256SUMS`
first, as described above.

## First run

Run WhatNext, then link your phone: on the phone, open
WhatsApp, then Settings, then Linked devices, then Link a
device, and scan the QR code WhatNext shows or enter its
pairing code. The first sync can take a little while;
chats appear as it completes.

## Removing WhatNext

Remove the package with the same tool that installed it:
`sudo dnf remove whatnext` on Fedora and RHEL,
`sudo apt remove whatnext` on Debian and Ubuntu,
`sudo pacman -R whatnext` on Arch, the Windows Settings
apps list for the installer, or dragging the app to the
Trash on macOS. For the AppImage and bare binary, delete
the file. Removing the app does not unlink it from your
phone: to end the link, remove the device under WhatsApp,
Settings, Linked devices on the phone.
