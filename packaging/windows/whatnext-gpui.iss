; WhatNext GPUI rehearsal installer (Inno Setup 6).
;
; Side by side with the shipped app, never over it: its own
; AppId, install folder, and output name, and no registry
; section at all, so a rehearsal install claims neither the
; whatNext:// scheme nor the autostart Run value from the
; shipped whatnext.exe. Called only by the manual
; gpui-release.yml lane; whatnext.iss stays the shipping
; installer. There is no MSI in this project; Inno Setup is
; the Windows packaging that exists, rehearsal included.
;
; Build: stage whatnext-gpui.exe and whatnext.ico next to
; this script, then run: ISCC.exe whatnext-gpui.iss

#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif

[Setup]
AppId={{8DBFE278-A63D-441E-B235-8886B43C184C}
AppName=WhatNext GPUI
AppVersion={#AppVersion}
AppVerName=WhatNext GPUI {#AppVersion}
AppPublisher=t3z4
AppPublisherURL=https://github.com/t3z4/WhatNext
AppSupportURL=https://github.com/t3z4/WhatNext/issues
AppUpdatesURL=https://github.com/t3z4/WhatNext/releases
DefaultDirName={localappdata}\Programs\WhatNextGPUI
DefaultGroupName=WhatNext GPUI
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=whatnext-gpui-Setup
SetupIconFile=whatnext.ico
UninstallDisplayName=WhatNext GPUI
UninstallDisplayIcon={app}\whatnext-gpui.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "whatnext-gpui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "whatnext.ico"; DestDir: "{app}"; Flags: ignoreversion
; The bundled spell-check dictionaries carry license terms
; that must ship with the binary: install the notice and both
; license texts under {app}\licenses\dicts.
Source: "dict-licenses\NOTICE.md"; DestDir: "{app}\licenses\dicts"; Flags: ignoreversion
Source: "dict-licenses\README-en_US.txt"; DestDir: "{app}\licenses\dicts"; Flags: ignoreversion
Source: "dict-licenses\LICENSE-id_ID"; DestDir: "{app}\licenses\dicts"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\WhatNext GPUI"; Filename: "{app}\whatnext-gpui.exe"; IconFilename: "{app}\whatnext.ico"
Name: "{userdesktop}\WhatNext GPUI"; Filename: "{app}\whatnext-gpui.exe"; IconFilename: "{app}\whatnext.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\whatnext-gpui.exe"; Description: "Launch WhatNext GPUI"; Flags: nowait postinstall skipifsilent
