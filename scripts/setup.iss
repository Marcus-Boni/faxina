; Inno Setup 6.7. Compiled by scripts/package.ps1.
#ifndef Version
  #error Run scripts/package.ps1
#endif

[Setup]
; Never change: it is how a new version finds the installed one.
AppId=dev.faxina.app
AppName=Faxina
AppVersion={#Version}
AppVerName=Faxina {#Version}
AppPublisher=Marcus Boni
AppPublisherURL=https://github.com/Marcus-Boni/faxina
AppSupportURL=https://github.com/Marcus-Boni/faxina/issues
VersionInfoVersion={#Version}
; Only for this person, so Windows does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Faxina
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Asks the person to close Faxina. Windows closing it by itself could stop a cleanup halfway.
AppMutex=dev.faxina.app
CloseApplications=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ShowLanguageDialog=no
WizardStyle=modern dynamic
SourceDir=..
OutputDir={#Out}
OutputBaseFilename={#Name}
SetupIconFile=crates\app\assets\icon.ico
WizardSmallImageFile=crates\app\assets\icon.png
WizardSmallImageFileDynamicDark=crates\app\assets\icon.png
UninstallDisplayIcon={app}\faxina.exe
UninstallDisplayName=Faxina

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "faxina.exe"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Faxina"; Filename: "{app}\faxina.exe"; AppUserModelID: "dev.faxina.app"
Name: "{autodesktop}\Faxina"; Filename: "{app}\faxina.exe"; AppUserModelID: "dev.faxina.app"; Tasks: desktopicon

[Run]
Filename: "{app}\faxina.exe"; Description: "{cm:LaunchProgram,Faxina}"; Flags: nowait postinstall skipifsilent
