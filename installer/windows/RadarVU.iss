; RadarVU installer for Windows x64 (Inno Setup 6). Built by .github/workflows/windows-linux.yml:
;   iscc /DAppVersion=1.1.0 /DArt=<build>\RadarVU_artefacts\Release /DLicenses=<collected licence folder> /DRoot=<repository> /DOut=<output folder> installer\windows\RadarVU.iss

#ifndef AppVersion
  #error AppVersion is required
#endif

[Setup]
AppId={{35FC2850-34D4-4370-A05B-E365E64B9DB4}
AppName=RadarVU
AppVersion={#AppVersion}
AppVerName=RadarVU {#AppVersion}
AppPublisher=OpenGrid
AppPublisherURL=https://opengrid.studio
AppSupportURL=https://github.com/MistaMin/RadarVU
DefaultDirName={commoncf64}\OpenGrid\RadarVU
DisableDirPage=yes
DisableProgramGroupPage=yes
LicenseFile={#Root}\BINARY_LICENSE.txt
OutputDir={#Out}
OutputBaseFilename=RadarVU-{#AppVersion}-windows-x64-setup
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes
UninstallDisplayName=RadarVU {#AppVersion}
VersionInfoVersion={#AppVersion}
VersionInfoCompany=OpenGrid
VersionInfoProductName=RadarVU

[Types]
Name: "full"; Description: "All formats"
Name: "custom"; Description: "Choose formats"; Flags: iscustom

[Components]
Name: "vst3"; Description: "VST3 (Common Files\VST3)"; Types: full custom
Name: "clap"; Description: "CLAP (Common Files\CLAP)"; Types: full custom
Name: "lv2"; Description: "LV2 (Common Files\LV2)"; Types: full custom

[Files]
Source: "{#Art}\VST3\RadarVU.vst3\*"; DestDir: "{commoncf64}\VST3\RadarVU.vst3"; Components: vst3; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#Art}\CLAP\RadarVU.clap"; DestDir: "{commoncf64}\CLAP"; Components: clap; Flags: ignoreversion
Source: "{#Art}\LV2\RadarVU.lv2\*"; DestDir: "{commoncf64}\LV2\RadarVU.lv2"; Components: lv2; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\BINARY_LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\THIRD_PARTY_LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\docs\USER_MANUAL.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Licenses}\*"; DestDir: "{app}\third-party"; Flags: ignoreversion recursesubdirs
