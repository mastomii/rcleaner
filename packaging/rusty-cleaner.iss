; Windows installer for Rusty Cleaner, built with Inno Setup 6 (https://jrsoftware.org/isinfo.php).
; Normally run through packaging\package.ps1, which passes the version and paths:
;   ISCC.exe /DAppVersion=0.1.0 /DExe=..\target\release\rusty-cleaner.exe /DOutDir=..\dist packaging\rusty-cleaner.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Exe
  #define Exe "..\target\release\rusty-cleaner.exe"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
; Never change AppId: Windows uses it to recognise upgrades of the same app.
AppId={{A3E9C1F4-5B27-4D8E-9C61-2F7B0D4E8A13}
AppName=Rusty Cleaner
AppVersion={#AppVersion}
AppVerName=Rusty Cleaner {#AppVersion}
AppPublisher=mastomii
AppPublisherURL=https://github.com/mastomii/rcleaner
AppSupportURL=https://github.com/mastomii/rcleaner/issues
AppUpdatesURL=https://github.com/mastomii/rcleaner/releases
DefaultDirName={autopf}\Rusty Cleaner
DefaultGroupName=Rusty Cleaner
DisableProgramGroupPage=yes
; Per-user by default (no admin prompt); the user may choose an all-users install instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
SetupIconFile=..\assets\rusty-cleaner.ico
UninstallDisplayIcon={app}\Rusty Cleaner.exe
UninstallDisplayName=Rusty Cleaner
OutputDir={#OutDir}
OutputBaseFilename=rusty-cleaner-{#AppVersion}-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "Rusty Cleaner.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\assets\fonts\LICENSES.txt"; DestDir: "{app}"; DestName: "FONT-LICENSES.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rusty Cleaner"; Filename: "{app}\Rusty Cleaner.exe"
Name: "{autodesktop}\Rusty Cleaner"; Filename: "{app}\Rusty Cleaner.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Rusty Cleaner.exe"; Description: "Launch Rusty Cleaner"; Flags: nowait postinstall skipifsilent
