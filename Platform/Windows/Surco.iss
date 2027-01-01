; Surco-Setup.exe, with Inno Setup 7 (.github/actions/windows): what the .zip has, put where the app can update itself.
;   ISCC -DVersion=0.0.5 -DPackage=<the folder that was zipped> Platform\Windows\Surco.iss

[Setup]
; What Windows knows it by: another one would be another app beside it.
AppId=io.github.niiihuel.surco
AppName=Surco
AppVersion={#Version}
AppVerName=Surco
AppPublisher=Niiihuel
AppPublisherURL=https://github.com/Niiihuel/surco
AppMutex=io.github.niiihuel.surco
; The user's own programs. In Program Files the app could not replace itself (Engine/src/update.rs).
PrivilegesRequired=lowest
DefaultDirName={autopf}\Surco
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ShowLanguageDialog=no
WizardStyle=modern dynamic windows11 hidebevels
WizardImageFile=Setup.png
WizardImageFileDynamicDark=Setup.png
WizardSmallImageFile=SetupIcon.png
WizardSmallImageFileDynamicDark=SetupIcon.png
SetupIconFile=Surco.ico
UninstallDisplayIcon={app}\surco.exe
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..
OutputBaseFilename=Surco-Setup

[Languages]
Name: en; MessagesFile: "compiler:Default.isl"
Name: es; MessagesFile: "compiler:Languages\Spanish.isl"

[Messages]
en.WelcomeLabel1=Surco
en.WelcomeLabel2=All your music, in one place.%n%nIt is installed for you alone, without an administrator’s password.%n%nIt takes a graphics card with Vulkan, and Chrome or Edge.
en.ClickNext=
en.WizardSelectTasks=Shortcuts
en.SelectTasksDesc=Where do you want to open Surco from?
en.SelectTasksLabel2=It is always in the Start menu. It can also be on the desktop.
en.FinishedHeadingLabel=Surco is ready
en.FinishedLabel=You can open it from the Start menu. New versions are installed from Surco itself.
en.ClickFinish=
es.WelcomeLabel1=Surco
es.WelcomeLabel2=Toda tu música, en un solo lugar.%n%nSe instala solo para tu usuario, sin contraseña de administrador.%n%nNecesita una placa de video con Vulkan, y Chrome o Edge.
es.ClickNext=
es.WizardSelectTasks=Accesos directos
es.SelectTasksDesc=¿Desde dónde quieres abrir Surco?
es.SelectTasksLabel2=Siempre está en el menú Inicio. También puede estar en el escritorio.
es.FinishedHeadingLabel=Surco está listo
es.FinishedLabel=Puedes abrirlo desde el menú Inicio. Las versiones nuevas se instalan desde el propio Surco.
es.ClickFinish=

[Tasks]
Name: desktop; Description: "{cm:CreateDesktopIcon}"

[InstallDelete]
; Another version's, which has its number in its name.
Type: files; Name: "{app}\*.dll"

[Files]
Source: "{#Package}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Surco"; Filename: "{app}\surco.exe"
Name: "{autodesktop}\Surco"; Filename: "{app}\surco.exe"; Tasks: desktop

[Run]
Filename: "{app}\surco.exe"; Description: "{cm:LaunchProgram,Surco}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What the app's own updates left.
Type: files; Name: "{app}\*.dll"
Type: filesandordirs; Name: "{app}\.surco-old"
Type: filesandordirs; Name: "{app}\.surco-new"

[Code]
// The app updates itself and this number would stay behind, so Windows shows none.
procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    RegDeleteValue(HKA, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#SetupSetting("AppId")}_is1', 'DisplayVersion');
end;
