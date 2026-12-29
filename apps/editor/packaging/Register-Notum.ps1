# Register the editor in this folder for the current Windows user.
[CmdletBinding()]
param([switch]$Unregister)

$ErrorActionPreference = 'Stop'
$editor = Join-Path $PSScriptRoot 'notum-editor.exe'
$appIcon = Join-Path $PSScriptRoot 'desktop\notum.ico'
$fileIcon = Join-Path $PSScriptRoot 'desktop\text-x-notum.ico'
$command = '"{0}" -- "%1"' -f $editor
$user = [Microsoft.Win32.Registry]::CurrentUser
$classes = 'Software\Classes'
$progId = 'Notum.Manuscript'
$app = "$classes\Applications\notum-editor.exe"
$caps = 'Software\Notum\Editor\Capabilities'
$extension = "$classes\.notum"

function Set-NotumValue([string]$Path, [string]$Name, [string]$Value) {
    $key = $user.CreateSubKey($Path)
    try {
        $key.SetValue($Name, $Value, [Microsoft.Win32.RegistryValueKind]::String)
    } finally {
        $key.Dispose()
    }
}

function Remove-NotumValue([string]$Path, [string]$Name, [string]$Expected) {
    $key = $user.OpenSubKey($Path, $true)
    if ($key) {
        try {
            if ($key.GetValue($Name) -eq $Expected) {
                $key.DeleteValue($Name, $false)
            }
        } finally {
            $key.Dispose()
        }
    }
}

if ($Unregister) {
    $current = [Microsoft.Win32.Registry]::GetValue(
        "HKEY_CURRENT_USER\$classes\$progId\shell\open\command", '', '')
    if ($current -ne $command) {
        throw 'This package is not the registered copy.'
    }
    Remove-NotumValue $extension '' $progId
    Remove-NotumValue "$extension\OpenWithProgids" $progId ''
    Remove-NotumValue 'Software\RegisteredApplications' 'Notum' $caps
    foreach ($key in @("$classes\$progId", $app, $caps)) {
        $user.DeleteSubKeyTree($key, $false)
    }
} else {
    foreach ($file in @($editor, $appIcon, $fileIcon)) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
            throw "Missing $file. Extract the complete Notum ZIP."
        }
    }
    Set-NotumValue "$classes\$progId" '' 'Notum manuscript'
    Set-NotumValue "$classes\$progId\DefaultIcon" '' ('"{0}",0' -f $fileIcon)
    Set-NotumValue "$classes\$progId\shell\open\command" '' $command
    Set-NotumValue "$extension\OpenWithProgids" $progId ''
    Set-NotumValue $app 'FriendlyAppName' 'Notum'
    Set-NotumValue "$app\DefaultIcon" '' ('"{0}",0' -f $appIcon)
    Set-NotumValue "$app\SupportedTypes" '.notum' ''
    Set-NotumValue "$app\shell\open\command" '' $command
    Set-NotumValue $caps 'ApplicationName' 'Notum'
    Set-NotumValue $caps 'ApplicationDescription' 'Edit and typeset Notum manuscripts'
    Set-NotumValue "$caps\FileAssociations" '.notum' $progId
    Set-NotumValue 'Software\RegisteredApplications' 'Notum' $caps
    # Leave explicit user choices and existing associations intact.
    if (-not [Microsoft.Win32.Registry]::GetValue('HKEY_CLASSES_ROOT\.notum', '', '')) {
        Set-NotumValue $extension '' $progId
    }
}

# Ask Explorer to refresh its file associations and icon cache.
if (-not ('Notum.Shell' -as [type])) {
    Add-Type -Namespace Notum -Name Shell -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern void SHChangeNotify(int eventId, uint flags, System.IntPtr item1, System.IntPtr item2);
'@
}
[Notum.Shell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
