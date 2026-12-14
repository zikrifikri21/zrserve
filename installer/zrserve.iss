; zrserve installer for Windows. Build: ISCC /DVersion=0.5.0 /DDist=<folder with the release files> installer\zrserve.iss
#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Dist
  #define Dist "..\dist"
#endif

[Setup]
AppId={{6F1C2A3B-5D4E-4B7A-9C10-3A5E2D8F4B61}
AppName=zrserve
AppVersion={#Version}
AppPublisher=zrserve
AppPublisherURL=https://github.com/zikrifikri21/zrserve
DefaultDirName={autopf}\zrserve
DefaultGroupName=zrserve
; per user by default: the program folder must stay writable (config, tools, databases, self-update)
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\assets\zrserve.ico
UninstallDisplayIcon={app}\zrserve-gui.exe
OutputDir=..\dist-setup
OutputBaseFilename=zrserve-v{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
DisableProgramGroupPage=yes

[Types]
Name: "typical"; Description: "Typical (Nginx, PHP, MySQL)"
Name: "full"; Description: "Everything"
Name: "custom"; Description: "Choose what to download"; Flags: iscustom

[Components]
Name: "core"; Description: "zrserve"; Types: typical full custom; Flags: fixed
Name: "nginx"; Description: "Nginx web server (downloaded)"; Types: typical full
Name: "php"; Description: "PHP (downloaded)"; Types: typical full
Name: "mysql"; Description: "MySQL (downloaded, large)"; Types: typical full
Name: "postgresql"; Description: "PostgreSQL (downloaded, large)"; Types: full
Name: "python"; Description: "Python (downloaded)"; Types: full
Name: "kotlin"; Description: "Kotlin compiler (downloaded, needs Java)"; Types: full
Name: "rust"; Description: "Rust with Cargo (downloaded by rustup, large)"; Types: full
Name: "nodejs"; Description: "Node.js (downloaded)"; Types: full
Name: "bun"; Description: "Bun (downloaded)"; Types: full
Name: "java"; Description: "Java JDK (downloaded)"; Types: full
Name: "maven"; Description: "Maven (downloaded)"; Types: full
Name: "gradle"; Description: "Gradle (downloaded)"; Types: full

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Dist}\*"; DestDir: "{app}"; Components: core; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{group}\zrserve"; Filename: "{app}\zrserve-gui.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\zrserve"; Filename: "{app}\zrserve-gui.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
; the first configuration (an existing one is never touched)
Filename: "{app}\zrserve.exe"; Parameters: "init"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Creating the configuration..."; Check: not UseLaragon
Filename: "{app}\zrserve.exe"; Parameters: "init --base ""{code:LaragonFolder}"" --www ""{code:LaragonFolder}\www"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Using your Laragon folders..."; Check: UseLaragon
; each ticked tool is downloaded from its official source; a failure can be retried on the Versions page
Filename: "{app}\zrserve.exe"; Parameters: "install nginx latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Nginx..."; Components: nginx
Filename: "{app}\zrserve.exe"; Parameters: "install php latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading PHP..."; Components: php
Filename: "{app}\zrserve.exe"; Parameters: "install mysql latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading MySQL (this takes a while)..."; Components: mysql
Filename: "{app}\zrserve.exe"; Parameters: "install postgresql latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading PostgreSQL..."; Components: postgresql
Filename: "{app}\zrserve.exe"; Parameters: "install nodejs latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Node.js..."; Components: nodejs
Filename: "{app}\zrserve.exe"; Parameters: "install bun latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Bun..."; Components: bun
Filename: "{app}\zrserve.exe"; Parameters: "install java latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Java..."; Components: java
Filename: "{app}\zrserve.exe"; Parameters: "install maven latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Maven..."; Components: maven
Filename: "{app}\zrserve.exe"; Parameters: "install gradle latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Gradle..."; Components: gradle
Filename: "{app}\zrserve.exe"; Parameters: "install python latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Python..."; Components: python
Filename: "{app}\zrserve.exe"; Parameters: "install kotlin latest"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Downloading Kotlin..."; Components: kotlin
Filename: "{app}\zrserve.exe"; Parameters: "install rust stable"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Installing Rust..."; Components: rust
Filename: "{app}\zrserve-gui.exe"; Description: "Start zrserve"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; stop what zrserve started, so the files can be removed. Projects, databases and downloaded tools stay.
Filename: "{app}\zrserve.exe"; Parameters: "stop"; WorkingDir: "{app}"; Flags: runhidden; RunOnceId: "StopServices"

[Code]
var
  LaragonPage: TInputOptionWizardPage;
  Laragon: String;

{ the first folder that looks like a Laragon installation, on any drive }
function FindLaragon: String;
var
  Letter: Integer;
  Drive, Folder, Pattern: String;
  Pass: Integer;
begin
  Result := '';
  for Letter := Ord('C') to Ord('Z') do
  begin
    Drive := Chr(Letter) + ':\';
    for Pass := 0 to 1 do
    begin
      if Pass = 0 then Folder := Drive + 'laragon\laragon' else Folder := Drive + 'laragon';
      if DirExists(Folder + '\bin') and (DirExists(Folder + '\www') or DirExists(Folder + '\usr')) then
      begin
        Result := Folder;
        Exit;
      end;
    end;
  end;
end;

procedure InitializeWizard;
begin
  Laragon := FindLaragon;
  if Laragon = '' then Exit;
  LaragonPage := CreateInputOptionPage(wpSelectDir, 'Laragon found',
    'Laragon is installed at ' + Laragon + '.', 'How should zrserve use it?', True, False);
  LaragonPage.Add('Use my Laragon folders in place. Its programs, databases and www folder stay where they are; nothing is moved or copied.');
  LaragonPage.Add('Start fresh in the folder chosen on the previous page. Laragon is not touched.');
  LaragonPage.SelectedValueIndex := 0;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (Laragon = '') and (LaragonPage <> nil) and (PageID = LaragonPage.ID);
end;

function UseLaragon: Boolean;
begin
  Result := (Laragon <> '') and (LaragonPage <> nil) and (LaragonPage.SelectedValueIndex = 0);
end;

function LaragonFolder(Param: String): String;
begin
  Result := Laragon;
end;
