# Tests scripts/install.ps1 against a local server (R17). It works with Windows PowerShell 5.1
# and PowerShell 7, and it starts the installer with the same PowerShell. It needs python and,
# without -PlatformOnly, rustc.
#
#   -Packages      A directory with the packages of a release candidate. Without it, the packages
#                  contain a small program.
#   -PlatformOnly  Tests only a platform without a package, for Windows on ARM64.
#   -Previous      The address of the public releases, to upgrade from the latest one.
#
# The test changes the search path of the user, and restores it at the end.

param(
    [string] $Packages,
    [string] $Previous,
    [switch] $PlatformOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$shell = (Get-Process -Id $PID).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ('apiman-test.' + [Guid]::NewGuid().ToString('N'))
$tree = Join-Path $work 'tree'
$state = Join-Path $work 'state'
$good = Join-Path $work 'good'
$target = 'x86_64-pc-windows-msvc'
$utf8 = New-Object Text.UTF8Encoding $false
$script:failures = 0
$script:passed = 0
$script:number = 0
$script:name = ''
foreach ($path in @($tree, $state, $good)) { [void] [IO.Directory]::CreateDirectory($path) }

$environment = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
$hadPath = $environment.GetValueNames() -contains 'Path'
$oldPath = $environment.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$oldKind = 'ExpandString'
if ($hadPath) { $oldKind = $environment.GetValueKind('Path') }

function Get-UserPath { return $environment.GetValue('Path', '', 'DoNotExpandEnvironmentNames') }

# --- Release trees -----------------------------------------------------------------------------

# Creates the small program. The text at the end of the file selects its behavior.
function Build-Program {
    $source = Join-Path $work 'sample.rs'
    [IO.File]::WriteAllText($source, @'
use std::{env, fs, process, thread, time::Duration};
fn main() {
    if env::args().any(|argument| argument == "--wait") {
        thread::sleep(Duration::from_secs(60));
    }
    let bytes = fs::read(env::current_exe().unwrap()).unwrap();
    let start = bytes.iter().rposition(|byte| *byte == b'#').unwrap() + 1;
    let text = String::from_utf8_lossy(&bytes[start..]).into_owned();
    if let Some(message) = text.strip_prefix("fail:") {
        eprintln!("{message}");
        process::exit(3);
    }
    println!("{text}");
}
'@, $utf8)
    & rustc -C opt-level=s -o (Join-Path $work 'sample.exe') $source
    if ($LASTEXITCODE -ne 0) { throw 'rustc cannot build the small program' }
}

function New-Program([string] $Path, [string] $Text) {
    [void] [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    $bytes = [IO.File]::ReadAllBytes((Join-Path $work 'sample.exe')) + $utf8.GetBytes("#$Text")
    [IO.File]::WriteAllBytes($Path, [byte[]] $bytes)
}

function New-Package([string] $Directory, [string] $Version, [string] $Preset, [string] $Text) {
    $stage = Join-Path $work ('stage.' + [Guid]::NewGuid().ToString('N'))
    New-Program (Join-Path $stage 'apiman.exe') $Text
    [IO.File]::WriteAllText((Join-Path $stage 'LICENSE'), 'license')
    [void] [IO.Directory]::CreateDirectory($Directory)
    $package = Join-Path $Directory "apiman-$Version-$Preset-$target.zip"
    if ([IO.File]::Exists($package)) { [IO.File]::Delete($package) }
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $package)
}

function Write-Manifest([string] $Directory) {
    $lines = Get-ChildItem -LiteralPath $Directory -Filter 'apiman-*' | Sort-Object Name | ForEach-Object {
        (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant() + '  ' + $_.Name
    }
    [IO.File]::WriteAllText((Join-Path $Directory 'SHA256SUMS'), (($lines -join "`n") + "`n"), $utf8)
}

function Add-Version([string] $Release, [string] $Version) {
    $directory = Join-Path $Release "download/v$Version"
    foreach ($preset in @('tui', 'headless')) { New-Package $directory $Version $preset "apiman $Version" }
    Write-Manifest $directory
}

function Copy-Latest([string] $Release, [string] $Version) {
    $latest = Join-Path $Release 'latest/download'
    [void] [IO.Directory]::CreateDirectory($latest)
    Copy-Item -LiteralPath (Join-Path $Release "download/v$Version/SHA256SUMS") -Destination $latest -Force
}

# --- Cases -------------------------------------------------------------------------------------

function Start-Case([string] $Name) {
    Complete-Case
    $script:name = $Name
    $script:problems = @()
    $script:number++
    $script:caseDirectory = Join-Path $work "case $($script:number)"
    $script:local = Join-Path $script:caseDirectory 'local'
    $script:temp = Join-Path $script:caseDirectory 'temp'
    $script:release = Join-Path $tree "case-$($script:number)"
    $script:base = "$url/case-$($script:number)"
    $script:directory = Join-Path $script:local 'Programs\tui-apiman'
    $script:program = Join-Path $script:directory 'apiman.exe'
    $script:settings = @{}
    $script:result = $null
    foreach ($path in @($script:local, $script:temp)) { [void] [IO.Directory]::CreateDirectory($path) }
    Copy-Item -LiteralPath $good -Destination $script:release -Recurse
}

function Add-Problem([string] $Text) {
    $script:problems += $Text
}

function Complete-Case {
    if (-not $script:name) { return }
    if ($script:problems.Count -gt 0) {
        $script:failures++
        foreach ($problem in $script:problems) { Write-Output "FAIL $($script:name): $problem" }
        if ($script:result) {
            Write-Output "--- exit code $($script:result.Code), stdout:" $script:result.Output '--- stderr:' $script:result.Errors
        }
    } else {
        $script:passed++
        Write-Output "ok   $($script:name)"
    }
    $script:name = ''
}

# Starts a new PowerShell with the environment of the case.
function Invoke-Shell([string[]] $Arguments) {
    $start = New-Object Diagnostics.ProcessStartInfo $shell
    $start.Arguments = ($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.WorkingDirectory = $script:caseDirectory
    $values = @{
        TEMP = $script:temp; TMP = $script:temp; LOCALAPPDATA = $script:local
        APIMAN_BASE_URL = $script:base; NO_COLOR = '1'
    }
    foreach ($key in $script:settings.Keys) { $values[$key] = $script:settings[$key] }
    foreach ($key in $values.Keys) { $start.EnvironmentVariables[$key] = $values[$key] }
    # PowerShell 7 adds its modules to this value, and Windows PowerShell cannot load them.
    [void] $start.EnvironmentVariables.Remove('PSModulePath')
    $process = [Diagnostics.Process]::Start($start)
    $process.StandardInput.Close()
    $errors = $process.StandardError.ReadToEndAsync()
    $output = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    $script:result = @{ Code = $process.ExitCode; Output = $output; Errors = $errors.Result }
}

function Invoke-Text([string] $Command) {
    Invoke-Shell @('-NoProfile', '-NonInteractive', '-Command', $Command)
}

# The documented command with parameters.
function Invoke-Install([string] $Parameters) {
    Invoke-Text "& ([scriptblock]::Create((irm $url/install.ps1))) $Parameters"
}

# PowerShell breaks long lines of an error, so the comparison ignores white space.
function Get-Plain([string] $Text) {
    return ($Text -replace '\x1b\[[0-9;]*m', '') -replace '[\s|]', ''
}

function Assert-Text([string] $Stream, [string] $Text) {
    if (-not (Get-Plain $script:result[$Stream]).Contains((Get-Plain $Text))) {
        Add-Problem "$Stream does not contain: $Text"
    }
}

function Assert-Clean {
    # PowerShell itself can create files with these names in the temporary directory.
    $left = @(Get-ChildItem -LiteralPath $script:temp -Force | Where-Object { $_.Name -like 'apiman*' })
    if ($left.Count -gt 0) { Add-Problem "temporary files remain: $left" }
    $left = @(Get-ChildItem -LiteralPath $script:caseDirectory -Recurse -Force -Filter '.apiman*')
    if ($left.Count -gt 0) { Add-Problem "a staged file remains: $left" }
}

function Assert-Failure([string[]] $Texts) {
    if ($script:result.Code -ne 1) { Add-Problem "the exit code is $($script:result.Code), not 1" }
    Assert-Text 'Errors' 'error: '
    foreach ($text in $Texts) { Assert-Text 'Errors' $text }
    Assert-Clean
}

function Assert-NotInstalled {
    if (Test-Path -LiteralPath $script:program) { Add-Problem "the installer created $($script:program)" }
}

function Get-Hash([string] $Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
}

function Assert-Installed([string] $Preset, [string] $Version, [string] $Directory = $script:directory) {
    $program = Join-Path $Directory 'apiman.exe'
    if ($script:result.Code -ne 0) { Add-Problem "the exit code is $($script:result.Code), not 0" }
    Assert-Text 'Output' "Installed apiman $Version ($Preset): $program"
    if (-not (Test-Path -LiteralPath $program)) {
        Add-Problem "$program does not exist"
        return
    }
    if ((& $program --version) -ne "apiman $Version") { Add-Problem "$program does not start" }
    if (@(Get-ChildItem -LiteralPath $Directory -Force).Count -ne 1) {
        Add-Problem 'the install directory has other files'
    }
    $compare = Join-Path $script:caseDirectory ('compare.' + [Guid]::NewGuid().ToString('N'))
    [IO.Compression.ZipFile]::ExtractToDirectory(
        (Join-Path $script:release "download/v$Version/apiman-$Version-$Preset-$target.zip"), $compare)
    if ((Get-Hash (Join-Path $compare 'apiman.exe')) -ne (Get-Hash $program)) {
        Add-Problem "$program is a different file"
    }
    if (Get-Item -LiteralPath $program -Stream 'Zone.Identifier' -ErrorAction SilentlyContinue) {
        Add-Problem 'the program has the mark of a downloaded file'
    }
    Assert-Clean
}

function Assert-OldProgram {
    if ((& $script:program --version) -ne 'apiman 0.0.1') { Add-Problem 'the old program does not start' }
    if (@(Get-ChildItem -LiteralPath $script:directory -Force).Count -ne 1) {
        Add-Problem 'the install directory has other files'
    }
}

function Get-Latest { return [IO.File]::ReadAllText((Join-Path $good 'latest/download/SHA256SUMS')) }

function Set-Latest([string] $Text) {
    [IO.File]::WriteAllText((Join-Path $script:release 'latest/download/SHA256SUMS'), $Text, $utf8)
}

# --- Start ---------------------------------------------------------------------------------------

$server = $null
try {
    $python = (Get-Command python -CommandType Application | Select-Object -First 1).Path
    $quoted = @((Join-Path $PSScriptRoot 'server.py'), $tree, $state) | ForEach-Object { '"' + $_ + '"' }
    $server = Start-Process -FilePath $python -ArgumentList $quoted -PassThru -WindowStyle Hidden
    $portFile = Join-Path $state 'port'
    for ($try = 0; -not (Test-Path -LiteralPath $portFile); $try++) {
        if ($try -ge 300) { throw 'the server does not start' }
        Start-Sleep -Milliseconds 100
    }
    $url = 'http://127.0.0.1:' + [IO.File]::ReadAllText($portFile).Trim()

    $installer = Join-Path $root 'scripts/install.ps1'
    $version = '0.1.0'
    if ($Packages) {
        $Packages = (Resolve-Path -LiteralPath $Packages).Path
        $found = @(Get-ChildItem -LiteralPath $Packages -Filter "apiman-*-tui-$target.zip")
        $version = $found[0].Name.Substring(7, $found[0].Name.Length - 7 - "-tui-$target.zip".Length)
        $directory = Join-Path $good "download/v$version"
        [void] [IO.Directory]::CreateDirectory($directory)
        Copy-Item -Path (Join-Path $Packages "apiman-*-$target.zip") -Destination $directory
        Copy-Item -LiteralPath (Join-Path $Packages 'SHA256SUMS') -Destination $directory
        $candidate = Join-Path $Packages 'install.ps1'
        if (Test-Path -LiteralPath $candidate) { $installer = $candidate }
    } elseif ($PlatformOnly) {
        $directory = Join-Path $good "download/v$version"
        [void] [IO.Directory]::CreateDirectory($directory)
        [IO.File]::WriteAllText((Join-Path $directory 'SHA256SUMS'),
            ('0' * 64) + "  apiman-$version-tui-$target.zip`n", $utf8)
    }
    if (-not $PlatformOnly) { Build-Program }
    if (-not $Packages -and -not $PlatformOnly) { Add-Version $good $version }
    Copy-Latest $good $version
    Copy-Item -LiteralPath $installer -Destination (Join-Path $tree 'install.ps1')
    $package = "apiman-$version-tui-$target.zip"
    Write-Output "PowerShell: $($PSVersionTable.PSVersion), version: $version"

    if ($PlatformOnly) {
        Start-Case 'Windows on ARM64 has no package'
        Invoke-Text "irm $url/install.ps1 | iex"
        Assert-Failure @('aarch64-pc-windows-msvc', 'no package is published yet',
            'https://github.com/jefersonmombach/tui-apiman#build-from-source')
        Assert-NotInstalled
        Complete-Case
        Write-Output "$($script:passed) passed, $($script:failures) failed"
        exit $script:failures
    }

    # --- Default installation and options (US1, US2, US3) ----------------------------------------

    Start-Case 'the documented command'
    $before = Get-UserPath
    Invoke-Text "irm $url/install.ps1 | iex"
    Assert-Installed 'tui' $version
    Assert-Text 'Output' "The search path does not contain $($script:directory)"
    Assert-Text 'Output' "`$env:Path = '$($script:directory);' + `$env:Path"
    if ((Get-UserPath) -cne $before) { Add-Problem 'the installer changed the search path' }
    if ($script:result.Errors.Trim()) { Add-Problem 'stderr is not empty' }

    Start-Case 'the headless preset from the environment, and then the interactive preset'
    Invoke-Text "`$env:APIMAN_PRESET = 'headless'; irm $url/install.ps1 | iex"
    Assert-Installed 'headless' $version
    if ($Packages) {
        $help = & $script:program --help
        if ($LASTEXITCODE -ne 0 -or "$help" -notmatch 'run') { Add-Problem 'apiman --help fails' }
        Copy-Item -LiteralPath (Join-Path $root 'scripts/tests/smoke/server/health.json') -Destination $script:release
        $run = & $script:program run --var "base_url=$($script:base)" (Join-Path $root 'scripts/tests/smoke/collection')
        if ($LASTEXITCODE -ne 0) { Add-Problem "the collection fails: $run" }
    }
    Invoke-Install ''
    Assert-Installed 'tui' $version

    Start-Case 'parameters have priority over the environment'
    Add-Version $script:release '0.0.2'
    $script:settings = @{ APIMAN_PRESET = 'tui'; APIMAN_VERSION = '9.9.9'; APIMAN_INSTALL_DIR = 'wrong' }
    $other = Join-Path $script:caseDirectory "my own 'programs'"
    Invoke-Install "-Preset headless -Version 0.0.2 -InstallDir '$($other.Replace("'", "''"))\'"
    Assert-Installed 'headless' '0.0.2' $other

    Start-Case 'all settings from the environment and a relative directory'
    Add-Version $script:release '0.0.2'
    $script:settings = @{ APIMAN_PRESET = 'headless'; APIMAN_VERSION = 'v0.0.2'; APIMAN_INSTALL_DIR = 'relative' }
    Invoke-Install ''
    Assert-Installed 'headless' '0.0.2' (Join-Path $script:caseDirectory 'relative')

    $refused = @(
        @('-Preset full', 'unknown preset: full', 'tui and headless'),
        @('-Preset TUI', 'unknown preset: TUI', 'tui and headless'),
        @('-Version 1.2', 'invalid version: 1.2', '0.1.0'),
        @('-Version 1.2.3+build', 'invalid version: 1.2.3+build', '0.1.0'),
        @('-Version ../../x', 'invalid version: ../../x', '0.1.0'),
        @('-BaseUrl http://example.com', 'invalid base address: http://example.com', 'https://'),
        @('-BaseUrl http://localhost.example.com', 'invalid base address', 'https://'),
        @('-BaseUrl http://127.0.0.1@example.com', 'invalid base address', 'https://'),
        @('-BaseUrl ftp://127.0.0.1', 'invalid base address', 'https://'),
        @('-BaseUrl text', 'invalid base address', 'https://')
    )
    foreach ($case in $refused) {
        Start-Case "refused parameters: $($case[0])"
        Invoke-Install $case[0]
        Assert-Failure @($case[1], $case[2])
        Assert-NotInstalled
        $requests = [IO.File]::ReadAllText((Join-Path $state 'requests'))
        if ($requests.Contains("/case-$($script:number)/")) { Add-Problem 'the server got a request' }
    }

    Start-Case 'an unknown parameter'
    Invoke-Install '-Unknown'
    if ($script:result.Code -eq 0) { Add-Problem 'the exit code is 0' }
    Assert-Text 'Errors' 'Unknown'
    Assert-NotInstalled

    Start-Case 'an invalid search path setting'
    $script:settings = @{ APIMAN_ADD_TO_PATH = 'yes' }
    Invoke-Install ''
    Assert-Failure @('APIMAN_ADD_TO_PATH: yes', '0 and 1')

    Start-Case 'new directories give write permission only to the user and the system'
    Invoke-Install ''
    Assert-Installed 'tui' $version
    $allowed = @([Security.Principal.WindowsIdentity]::GetCurrent().User.Value, 'S-1-5-32-544', 'S-1-5-18')
    foreach ($path in @((Join-Path $script:local 'Programs'), $script:directory, $script:program)) {
        $rules = (Get-Acl -LiteralPath $path).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
        foreach ($rule in $rules) {
            if ($allowed -notcontains $rule.IdentityReference.Value) {
                Add-Problem "$path gives $($rule.FileSystemRights) to $($rule.IdentityReference)"
            }
        }
    }

    Start-Case 'an install directory that the user cannot create'
    $file = Join-Path $script:caseDirectory 'file'
    [IO.File]::WriteAllText($file, 'x')
    Invoke-Install "-InstallDir '$file\bin'"
    Assert-Failure @("$file\bin", '-InstallDir')

    Start-Case 'an unknown version'
    Invoke-Install '-Version 9.9.9'
    Assert-Failure @('the version 9.9.9 does not exist', '0.1.0')
    Assert-NotInstalled

    Start-Case 'no release'
    [IO.File]::Delete((Join-Path $script:release 'latest/download/SHA256SUMS'))
    Invoke-Install ''
    Assert-Failure @('no release is available')

    Start-Case 'a server that does not answer'
    $script:base = 'http://127.0.0.1:1'
    Invoke-Install ''
    Assert-Failure @('cannot download http://127.0.0.1:1/latest/download/SHA256SUMS')

    Start-Case 'a platform without a package'
    Set-Latest ((Get-Latest).Replace($target, 'other-platform'))
    Invoke-Install ''
    Assert-Failure @($target, 'no package is published yet',
        'https://github.com/jefersonmombach/tui-apiman#build-from-source')
    Assert-NotInstalled

    # --- Integrity (US4) ---------------------------------------------------------------------------

    $entry = ((Get-Latest).Split("`n") | Where-Object { $_.EndsWith("  $package") })
    $damages = @(
        @('a changed package', "the checksum of $package is wrong", {
                $path = Join-Path $script:release "download/v$version/$package"
                [IO.File]::WriteAllBytes($path, [byte[]] ([IO.File]::ReadAllBytes($path) + [byte] 1))
            }),
        @('a different checksum in the manifest', 'expected: 00000000', {
                Set-Latest ((Get-Latest).Replace($entry, '00000000' + $entry.Substring(8)))
            }),
        @('a manifest without the entry', $package, { Set-Latest ((Get-Latest).Replace("$entry`n", '')) }),
        @('an empty manifest', 'SHA256SUMS is malformed', { Set-Latest '' }),
        @('a manifest with a short checksum', 'SHA256SUMS is malformed', {
                Set-Latest ((Get-Latest).Replace($entry, $entry.Substring(1)))
            }),
        @('a manifest with one malformed line', 'SHA256SUMS is malformed', {
                Set-Latest ((Get-Latest) + "<html>`n")
            }),
        @('a manifest with a repeated entry', 'SHA256SUMS is malformed', { Set-Latest ((Get-Latest) + "$entry`n") }),
        @('an incomplete manifest', 'SHA256SUMS is malformed', { Set-Latest ((Get-Latest).TrimEnd("`n")) }),
        @('a missing package', 'cannot download', {
                [IO.File]::Delete((Join-Path $script:release "download/v$version/$package"))
            }),
        @('an incomplete download', $package, { $script:base = "$url/truncated/case-$($script:number)" })
    )
    foreach ($damage in $damages) {
        foreach ($old in @($false, $true)) {
            Start-Case "$($damage[0]), old program: $old"
            if ($old) { New-Program $script:program 'apiman 0.0.1' }
            & $damage[2]
            Invoke-Install ''
            Assert-Failure @($damage[1])
            if ($old) { Assert-OldProgram } else { Assert-NotInstalled }
        }
    }

    Start-Case 'an incomplete installer'
    $text = [IO.File]::ReadAllText($installer).TrimEnd()
    $lengths = @(1..200 | ForEach-Object { $text.Length - $_ }) +
        @(1..50 | ForEach-Object { [int] ($text.Length * $_ / 51) })
    foreach ($length in $lengths) {
        $tokens = $null
        $errors = $null
        $syntax = [Management.Automation.Language.Parser]::ParseInput(
            $text.Substring(0, $length), [ref] $tokens, [ref] $errors)
        # A cut in the first comment is valid, but it has no command.
        if (@($errors).Count -eq 0 -and $syntax.EndBlock.Statements.Count -gt 0) {
            Add-Problem "the first $length characters are a complete script"
        }
    }

    Start-Case 'a stop during a slow download'
    New-Program $script:program 'apiman 0.0.1'
    $values = @{ TEMP = $script:temp; TMP = $script:temp; LOCALAPPDATA = $script:local
        APIMAN_BASE_URL = "$url/slow/case-$($script:number)"
    }
    $saved = @{}
    foreach ($key in $values.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $values[$key])
    }
    try {
        # Stop() does the same as Ctrl+C.
        $runner = [PowerShell]::Create()
        [void] $runner.AddScript("irm $url/install.ps1 | iex")
        $handle = $runner.BeginInvoke()
        $request = "/slow/case-$($script:number)/download/"
        for ($try = 0; -not [IO.File]::ReadAllText((Join-Path $state 'requests')).Contains($request); $try++) {
            if ($try -ge 100 -or $handle.IsCompleted) {
                Add-Problem "the download does not start: $($runner.Streams.Error)"
                break
            }
            Start-Sleep -Milliseconds 100
        }
        Start-Sleep -Milliseconds 500
        $runner.Stop()
        $runner.Dispose()
    } finally {
        foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
    }
    Assert-Clean
    Assert-OldProgram

    # --- User session (R13) ------------------------------------------------------------------------

    Start-Case 'the session stays open and keeps its settings after an error'
    $show = '$ErrorActionPreference, $ProgressPreference, [Net.ServicePointManager]::SecurityProtocol -join 9'
    Invoke-Text "`$a = $show; try { irm $url/install.ps1 | iex } catch { 'caught' }; `$b = $show; if (`$a -ceq `$b) { 'equal' }; `$null = `$notDefined; 'open'"
    Assert-Text 'Output' 'equal'
    Assert-Text 'Output' 'open'

    foreach ($kind in @('-Command', '-File')) {
        Start-Case "the exit code of $kind after an error"
        $script:base = 'http://127.0.0.1:1'
        if ($kind -eq '-File') {
            Invoke-Shell @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $installer)
        } else {
            Invoke-Text "irm $url/install.ps1 | iex"
        }
        Assert-Failure @('cannot download')
    }

    # --- Search path (US5) -------------------------------------------------------------------------

    Start-Case 'the search path update adds one entry and keeps the other text'
    $before = '%USERPROFILE%\bin;C:\Other Tools\;;"C:\quoted"'
    $environment.SetValue('Path', $before, 'ExpandString')
    Invoke-Install '-AddToPath'
    Assert-Installed 'tui' $version
    if ((Get-UserPath) -cne "$before;$($script:directory)") { Add-Problem "wrong search path: $(Get-UserPath)" }
    if ($environment.GetValueKind('Path') -ne 'ExpandString') { Add-Problem 'the value type changed' }
    $script:settings = @{ APIMAN_ADD_TO_PATH = '1' }
    Invoke-Install ''
    if ((Get-UserPath) -cne "$before;$($script:directory)") { Add-Problem "wrong second change: $(Get-UserPath)" }

    Start-Case 'the setting APIMAN_ADD_TO_PATH and a value of the type String'
    $environment.SetValue('Path', 'C:\one;', 'String')
    $script:settings = @{ APIMAN_ADD_TO_PATH = '1' }
    Invoke-Install ''
    if ((Get-UserPath) -cne "C:\one;$($script:directory)") { Add-Problem "wrong search path: $(Get-UserPath)" }
    if ($environment.GetValueKind('Path') -ne 'String') { Add-Problem 'the value type changed' }

    foreach ($form in @('upper case', 'a variable', 'quotes and a backslash')) {
        Start-Case "the search path contains the directory with $form"
        $directory = Join-Path $env:USERPROFILE "apiman-test-$($script:number)"
        $entry = switch ($form) {
            'upper case' { $directory.ToUpperInvariant() }
            'a variable' { "%USERPROFILE%\apiman-test-$($script:number)" }
            default { "`"$directory\`"" }
        }
        $environment.SetValue('Path', "C:\one;$entry", 'ExpandString')
        Invoke-Install "-AddToPath -InstallDir '$directory'"
        Assert-Installed 'tui' $version $directory
        if ((Get-UserPath) -cne "C:\one;$entry") { Add-Problem "wrong search path: $(Get-UserPath)" }
        [IO.Directory]::Delete($directory, $true)
    }

    Start-Case 'a different apiman comes first'
    $otherDirectory = Join-Path $script:caseDirectory 'other'
    New-Program (Join-Path $otherDirectory 'apiman.exe') 'other'
    $script:settings = @{ Path = "$otherDirectory;$($script:directory);$env:Path" }
    Invoke-Install ''
    Assert-Installed 'tui' $version
    Assert-Text 'Errors' "warning: a different apiman comes first in the search path: $otherDirectory\apiman.exe"

    # --- Upgrades (US6) ----------------------------------------------------------------------------

    Start-Case 'an upgrade'
    New-Program $script:program 'apiman 0.0.1'
    Invoke-Install ''
    Assert-Installed 'tui' $version

    Start-Case 'an earlier version, and a test version only after a selection'
    Add-Version $script:release '0.0.2'
    Add-Version $script:release '99.0.0-rc.1'
    Invoke-Install ''
    Assert-Installed 'tui' $version
    Invoke-Install '-Version 0.0.2'
    Assert-Installed 'tui' '0.0.2'
    Invoke-Install '-Version v99.0.0-rc.1'
    Assert-Installed 'tui' '99.0.0-rc.1'

    foreach ($case in @(@('fail:missing library', 'does not start'), @('apiman 5.0.0', 'wrong version: apiman 5.0.0'))) {
        Start-Case "a new program that is wrong: $($case[0])"
        New-Program $script:program 'apiman 0.0.1'
        New-Package (Join-Path $script:release "download/v$version") $version 'tui' $case[0]
        Write-Manifest (Join-Path $script:release "download/v$version")
        Copy-Latest $script:release $version
        Invoke-Install ''
        Assert-Failure @($case[1])
        Assert-OldProgram
    }

    Start-Case 'an executable in use'
    New-Program $script:program 'apiman 0.0.1'
    $running = Start-Process -FilePath $script:program -ArgumentList '--wait' -PassThru -WindowStyle Hidden
    try {
        Invoke-Install ''
        Assert-Failure @("cannot replace $($script:program)", 'close apiman')
        Assert-OldProgram
    } finally {
        $running.Kill()
        $running.WaitForExit()
    }
    Invoke-Install ''
    Assert-Installed 'tui' $version

    if ($Previous) {
        Start-Case 'an upgrade from the public release'
        $candidate = $script:base
        $script:base = $Previous
        Invoke-Install ''
        if ($script:result.Code -ne 0) { Add-Problem 'the public release does not install' }
        $script:base = $candidate
        Invoke-Install ''
        Assert-Installed 'tui' $version
    }

    Complete-Case
    Write-Output "$($script:passed) passed, $($script:failures) failed"
} finally {
    if ($hadPath) {
        $environment.SetValue('Path', $oldPath, $oldKind)
    } elseif ($environment.GetValueNames() -contains 'Path') {
        $environment.DeleteValue('Path')
    }
    $environment.Dispose()
    if ($server) { Stop-Process -Id $server.Id -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 300
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failures -gt 0) { exit 1 }
