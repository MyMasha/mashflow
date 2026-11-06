; ————————————————————————————————————————————————
;  MashFlow — script d'installation Inno Setup 6
;  Compilation : ISCC.exe installer\MashFlow.iss
; ————————————————————————————————————————————————

#define AppName "MashFlow"
#define AppVersion "1.0.15"
#define AppPublisher "MashFlow"
#define AppExe "MashFlow.exe"
#define AppURL "https://github.com/MyMasha/mashflow"
#define SrcExe "..\target\release\MashFlow.exe"
#define SrcIcon "..\assets\public\favicon.ico"

[Setup]
AppId={{B7D3F7B4-5F8E-4A7A-9C2E-3F7A1D6C8B21}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
VersionInfoCompany={#AppPublisher}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=no
DisableWelcomePage=no
UsePreviousAppDir=yes
PrivilegesRequired=lowest
OutputDir=..\release\desktop
OutputBaseFilename={#AppName}-Setup-{#AppVersion}
SetupIconFile={#SrcIcon}
WizardImageFile=wizard-large.bmp
WizardSmallImageFile=wizard-small.bmp
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=force
CloseApplicationsFilter=*.exe
RestartApplications=no
AllowNoIcons=yes

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
french.MaintTitle=Installation existante détectée
french.MaintDesc=MashFlow est déjà installé sur cet ordinateur. Que souhaitez-vous faire ?
french.MaintSub=Une installation précédente a été détectée dans : %1%nChoisissez une opération ci-dessous puis cliquez sur Suivant :
french.MaintUpdate=Mettre à jour MashFlow (recommandé — conserve vos projets, conversations et clés API)
french.MaintReinstall=Réinstaller MashFlow (réinstallation complète des fichiers de l'application)
french.MaintUninstall=Désinstaller MashFlow (supprimer MashFlow de cet ordinateur)
french.MaintUninstallConfirm=Voulez-vous vraiment désinstaller MashFlow de cet ordinateur ?
french.MaintUninstallDone=MashFlow a été désinstallé avec succès.
french.MaintUninstallError=Impossible de lancer le désinstallateur (code %1).

english.MaintTitle=Existing Installation Detected
english.MaintDesc=MashFlow is already installed on this computer. What would you like to do?
english.MaintSub=A previous installation was found in: %1%nSelect an action below and click Next:
english.MaintUpdate=Update MashFlow (recommended — keeps your projects, conversations and API keys)
english.MaintReinstall=Reinstall MashFlow (clean reinstallation of all application files)
english.MaintUninstall=Uninstall MashFlow (remove MashFlow from this computer)
english.MaintUninstallConfirm=Are you sure you want to uninstall MashFlow from this computer?
english.MaintUninstallDone=MashFlow has been uninstalled successfully.
english.MaintUninstallError=Unable to launch the uninstaller (code %1).

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: {#SrcExe}; DestDir: "{app}"; Flags: ignoreversion replacesameversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\_internal"

[Code]
const
  UninstallRegKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B7D3F7B4-5F8E-4A7A-9C2E-3F7A1D6C8B21}_is1';

var
  HasPreviousInstall: Boolean;
  PrevInstallDir: String;
  PrevUninstallExe: String;
  PrevVersion: String;
  MaintenancePage: TInputOptionWizardPage;

function StripQuotes(const S: String): String;
begin
  Result := Trim(S);
  if (Length(Result) >= 2) and (Result[1] = '"') and (Result[Length(Result)] = '"') then
    Result := Copy(Result, 2, Length(Result) - 2)
  else if (Length(Result) >= 2) and (Result[1] = '"') then
  begin
    Delete(Result, 1, 1);
    if Pos('"', Result) > 0 then
      Result := Copy(Result, 1, Pos('"', Result) - 1);
  end;
end;

procedure DetectPreviousInstallation;
var
  DefaultAppDir: String;
begin
  HasPreviousInstall := False;
  PrevInstallDir := '';
  PrevUninstallExe := '';
  PrevVersion := '';

  if not RegQueryStringValue(HKCU, UninstallRegKey, 'Inno Setup: App Path', PrevInstallDir) then
    if not RegQueryStringValue(HKCU, UninstallRegKey, 'InstallLocation', PrevInstallDir) then
      if not RegQueryStringValue(HKLM, UninstallRegKey, 'Inno Setup: App Path', PrevInstallDir) then
        RegQueryStringValue(HKLM, UninstallRegKey, 'InstallLocation', PrevInstallDir);

  if not RegQueryStringValue(HKCU, UninstallRegKey, 'UninstallString', PrevUninstallExe) then
    RegQueryStringValue(HKLM, UninstallRegKey, 'UninstallString', PrevUninstallExe);

  if not RegQueryStringValue(HKCU, UninstallRegKey, 'DisplayVersion', PrevVersion) then
    RegQueryStringValue(HKLM, UninstallRegKey, 'DisplayVersion', PrevVersion);

  PrevInstallDir := RemoveBackslashUnlessRoot(StripQuotes(PrevInstallDir));
  PrevUninstallExe := StripQuotes(PrevUninstallExe);

  DefaultAppDir := ExpandConstant('{localappdata}\Programs\{#AppName}');
  if (PrevInstallDir = '') and (FileExists(AddBackslash(DefaultAppDir) + '{#AppExe}') or FileExists(AddBackslash(DefaultAppDir) + 'unins000.exe')) then
    PrevInstallDir := DefaultAppDir;

  if (PrevUninstallExe = '') and (PrevInstallDir <> '') and FileExists(AddBackslash(PrevInstallDir) + 'unins000.exe') then
    PrevUninstallExe := AddBackslash(PrevInstallDir) + 'unins000.exe';

  if (PrevInstallDir <> '') and (DirExists(PrevInstallDir) or (PrevUninstallExe <> '')) then
    HasPreviousInstall := True;
end;

procedure InitializeWizard;
var
  InfoLabel: String;
begin
  DetectPreviousInstallation;
  if HasPreviousInstall then
  begin
    if (PrevInstallDir <> '') and (not WizardSilent) then
      WizardForm.DirEdit.Text := PrevInstallDir;

    if not WizardSilent then
    begin
      InfoLabel := PrevInstallDir;
      if PrevVersion <> '' then
        InfoLabel := InfoLabel + ' (v' + PrevVersion + ')';

      MaintenancePage := CreateInputOptionPage(
        wpWelcome,
        CustomMessage('MaintTitle'),
        CustomMessage('MaintDesc'),
        FmtMessage(CustomMessage('MaintSub'), [InfoLabel]),
        True,
        False
      );
      MaintenancePage.Add(CustomMessage('MaintUpdate'));
      MaintenancePage.Add(CustomMessage('MaintReinstall'));
      MaintenancePage.Add(CustomMessage('MaintUninstall'));
      MaintenancePage.SelectedValueIndex := 0;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  { Ferme toute instance de MashFlow.exe encore ouverte pour déverrouiller l'exécutable avant la copie }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;
  if HasPreviousInstall and (MaintenancePage <> nil) then
  begin
    { En mode Mise à jour (0) : on installe directement dans le dossier existant sans redemander le chemin }
    if MaintenancePage.SelectedValueIndex = 0 then
    begin
      if (PageID = wpSelectDir) or (PageID = wpSelectTasks) then
        Result := True;
    end
    { En mode Désinstallation (2) : on saute les pages d'installation }
    else if MaintenancePage.SelectedValueIndex = 2 then
    begin
      if (PageID = wpSelectDir) or (PageID = wpSelectTasks) or (PageID = wpReady) then
        Result := True;
    end;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  ResultCode: Integer;
begin
  Result := True;
  if HasPreviousInstall and (MaintenancePage <> nil) and (CurPageID = MaintenancePage.ID) then
  begin
    if (MaintenancePage.SelectedValueIndex = 0) or (MaintenancePage.SelectedValueIndex = 1) then
    begin
      if PrevInstallDir <> '' then
        WizardForm.DirEdit.Text := PrevInstallDir;
      { Ferme MashFlow.exe s'il tourne encore et supprime l'ancien exécutable pour garantir le remplacement }
      Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      if PrevInstallDir <> '' then
      begin
        if FileExists(AddBackslash(PrevInstallDir) + '{#AppExe}') then
          DeleteFile(AddBackslash(PrevInstallDir) + '{#AppExe}');
      end;
    end
    else if MaintenancePage.SelectedValueIndex = 2 then
    begin
      if MsgBox(CustomMessage('MaintUninstallConfirm'), mbConfirmation, MB_YESNO) <> IDYES then
      begin
        Result := False;
        Exit;
      end;

      Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      if (PrevUninstallExe <> '') and FileExists(PrevUninstallExe) then
      begin
        if not Exec(PrevUninstallExe, '/SILENT /NORESTART', '', SW_SHOW, ewWaitUntilTerminated, ResultCode) then
        begin
          MsgBox(FmtMessage(CustomMessage('MaintUninstallError'), [IntToStr(ResultCode)]), mbError, MB_OK);
          Result := False;
          Exit;
        end;
      end
      else if PrevInstallDir <> '' then
      begin
        DeleteFile(AddBackslash(PrevInstallDir) + '{#AppExe}');
        DelTree(AddBackslash(PrevInstallDir) + '_internal', True, True, True);
      end;

      MsgBox(CustomMessage('MaintUninstallDone'), mbInformation, MB_OK);
      Result := False;
      WizardForm.Close;
    end;
  end;
end;
