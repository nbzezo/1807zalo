#define MyAppName "1807zalo"
; Sentinel default: CI injects the real version from Cargo.toml at build time via
;   iscc /DMyAppVersion=<version> packaging/windows/installer.iss
; A local build without that flag intentionally gets 0.0.0 instead of a stale version.
#ifndef MyAppVersion
#define MyAppVersion "0.0.0"
#endif
#ifndef MyAppNumericVersion
#define MyAppNumericVersion MyAppVersion
#endif
#define MyAppPublisher "ctdoteam1110"
#define MyAppURL "https://github.com/nbzezo/1807zalo"
#define MyAppExeName "1807zalo.exe"
; Cargo target directory. package-local.ps1 passes /DMyAppTargetDir=<dir> when
; CARGO_TARGET_DIR points elsewhere; CI keeps the in-repo default.
#ifndef MyAppTargetDir
#define MyAppTargetDir "..\..\target"
#endif

[Setup]
AppId={{8F4E2D1A-9C3B-4E7F-A6D5-1B2C3D4E5F60}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Upgrades from ctdozlite would otherwise keep shortcuts in the old "ctdozlite" Start menu folder.
UsePreviousGroup=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\..\dist
OutputBaseFilename=1807zalo-setup-windows-x86_64
SetupIconFile=..\..\src\assets\app_icon.ico
; Use standard ZIP/DEFLATE non-solid packaging instead of solid LZMA2 streams and
; embed complete PE VersionInfo metadata so unsigned Inno Setup installers do not
; trigger Microsoft Defender ML Trojan false positives (#58).
Compression=zip/9
SolidCompression=no
SignedUninstaller=no
VersionInfoVersion={#MyAppNumericVersion}.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription=1807zalo Native Desktop Client Installer
VersionInfoTextVersion={#MyAppVersion}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppNumericVersion}.0
VersionInfoCopyright=Copyright (C) 2026 ctdoteam1110 (MIT OR Apache-2.0)
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MyAppTargetDir}\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Upgrades keep the previous install folder (same AppId), so drop the pre-rename executable
; and shortcuts; data files next to the executable are left untouched.
Type: files; Name: "{app}\ctdozlite.exe"
Type: files; Name: "{group}\ctdozlite.lnk"
Type: files; Name: "{autodesktop}\ctdozlite.lnk"
Type: files; Name: "{autoprograms}\ctdozlite.lnk"
Type: files; Name: "{autoprograms}\ctdozlite\ctdozlite.lnk"
Type: dirifempty; Name: "{autoprograms}\ctdozlite"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--gui"; WorkingDir: "{app}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--gui"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
; The app writes this value when the user turns on starting with Windows; only remove it on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#MyAppName}"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--gui"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
