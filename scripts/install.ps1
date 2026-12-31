# Installs apiman on Windows. It works with Windows PowerShell 5.1 and PowerShell 7.
#
#   irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1 | iex
#
# Parameters, and the environment settings with the same function:
#   -Preset <tui|headless>   APIMAN_PRESET            The preset to install. Default: tui
#   -Version <version>       APIMAN_VERSION           For example 0.1.0. Default: latest
#   -InstallDir <path>       APIMAN_INSTALL_DIR       Default: %LOCALAPPDATA%\Programs\tui-apiman
#   -AddToPath               APIMAN_ADD_TO_PATH=1     Adds the directory to the user search path
#   -BaseUrl <url>           APIMAN_BASE_URL          The address of the releases, for a mirror
#
# The file has only ASCII characters. All code is in one block, so an incomplete download is a
# syntax error, and the settings of the user session do not change. A failure uses "throw",
# because "exit" closes the terminal of the user.

[CmdletBinding(PositionalBinding = $false)]
param(
    [string] $Preset,
    [string] $Version,
    [string] $InstallDir,
    [string] $BaseUrl,
    [switch] $AddToPath
)

& {
    Set-StrictMode -Version Latest
    $ErrorActionPreference = 'Stop'
    # The progress bar makes downloads slow in Windows PowerShell.
    $ProgressPreference = 'SilentlyContinue'

    $releases = 'https://github.com/jefersonmombach/tui-apiman/releases'
    $sourceBuild = 'https://github.com/jefersonmombach/tui-apiman#build-from-source'

    function Fail([string] $Message) {
        throw "error: $Message"
    }

    # --- Options -----------------------------------------------------------------------------

    function Get-Choice([string] $Value, [string] $Setting, [string] $Default) {
        if ($Value) { return $Value }
        $fromEnvironment = [Environment]::GetEnvironmentVariable($Setting)
        if ($fromEnvironment) { return $fromEnvironment }
        return $Default
    }

    # Permits https, and http only for this computer.
    function Test-Address([Uri] $Address) {
        if ($Address.Scheme -eq 'https') { return $true }
        return $Address.Scheme -eq 'http' -and -not $Address.UserInfo -and
            @('127.0.0.1', 'localhost', '[::1]') -contains $Address.Host
    }

    # --- Downloads ---------------------------------------------------------------------------

    # Returns $false if the server does not have the file.
    function Save-File([string] $Address, [string] $Path) {
        try {
            $response = Invoke-WebRequest -Uri $Address -OutFile $Path -UseBasicParsing -PassThru
        } catch {
            $exception = $_.Exception
            $answer = $null
            if ($exception.PSObject.Properties['Response']) { $answer = $exception.Response }
            if ($answer -and [int] $answer.StatusCode -eq 404) { return $false }
            Fail "cannot download ${Address}: $($exception.Message)"
        }
        # Windows PowerShell follows a redirect from https to http.
        $base = $response.BaseResponse
        if ($base.PSObject.Properties['ResponseUri']) {
            $final = $base.ResponseUri
        } else {
            $final = $base.RequestMessage.RequestUri
        }
        if (-not (Test-Address $final)) {
            Fail "the download of $Address used an address without encryption: $final"
        }
        return $true
    }

    # Returns the checksum of each package in the manifest.
    function Read-Manifest([string] $Path) {
        $malformed = 'the checksum file SHA256SUMS is malformed; the installer changed nothing'
        $text = [IO.File]::ReadAllText($Path)
        if (-not $text.EndsWith("`n")) { Fail $malformed }
        $sums = @{}
        foreach ($line in $text.Substring(0, $text.Length - 1).Split("`n")) {
            if ($line -cnotmatch '\A([0-9a-f]{64})  ([0-9A-Za-z._-]+)\z') { Fail $malformed }
            if ($sums.ContainsKey($Matches[2])) { Fail $malformed }
            $sums[$Matches[2]] = $Matches[1]
        }
        return $sums
    }

    function Get-Checksum([string] $Path) {
        $algorithm = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($Path)
        try {
            return [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
        } finally {
            $stream.Dispose()
            $algorithm.Dispose()
        }
    }

    # --- Installation ------------------------------------------------------------------------

    # Creates the directory and its missing parents. Only the user, the administrators, and the
    # system get access. A directory that exists does not change.
    function Initialize-Directory([string] $Path) {
        if ([IO.Directory]::Exists($Path)) { return }
        $parent = [IO.Path]::GetDirectoryName($Path)
        if ($parent) { Initialize-Directory $parent }

        $security = New-Object Security.AccessControl.DirectorySecurity
        $security.SetAccessRuleProtection($true, $false)
        $user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        foreach ($sid in @($user, 'S-1-5-32-544', 'S-1-5-18')) {
            $identity = New-Object Security.Principal.SecurityIdentifier $sid
            $rule = New-Object Security.AccessControl.FileSystemAccessRule @(
                $identity, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')
            $security.AddAccessRule($rule)
        }
        $directory = [IO.Directory]::CreateDirectory($Path)
        if ($PSVersionTable.PSVersion.Major -ge 6) {
            [IO.FileSystemAclExtensions]::SetAccessControl($directory, $security)
        } else {
            $directory.SetAccessControl($security)
        }
    }

    # Starts the program with --version, and returns its output.
    function Get-ProgramVersion([string] $Path, [string] $Target) {
        $refused = "the new program does not start; the installer did not replace $Target"
        $start = New-Object Diagnostics.ProcessStartInfo $Path, '--version'
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        try {
            $process = [Diagnostics.Process]::Start($start)
        } catch {
            Fail "${refused}: $($_.Exception.Message)"
        }
        try {
            $errors = $process.StandardError.ReadToEndAsync()
            $output = $process.StandardOutput.ReadToEnd().Trim()
            $process.WaitForExit()
            if ($process.ExitCode -ne 0) {
                Fail "$refused (exit code $($process.ExitCode)): $output $($errors.Result.Trim())"
            }
            return $output
        } finally {
            $process.Dispose()
        }
    }

    # Puts the staged file in the place of the target in one step.
    function Move-Program([string] $Source, [string] $Target) {
        for ($try = 1; ; $try++) {
            try {
                if ([IO.File]::Exists($Target)) {
                    # Windows can replace a program that runs, but then the old file stays under a
                    # different name. This open fails for a program that runs.
                    [IO.File]::Open($Target, 'Open', 'ReadWrite', 'None').Dispose()
                    # PowerShell changes $null to an empty text, so the backup name needs NullString.
                    [IO.File]::Replace($Source, $Target, [NullString]::Value)
                } else {
                    [IO.File]::Move($Source, $Target)
                }
                return
            } catch {
                # A virus scanner can hold a new file for a moment.
                if ($try -ge 5) {
                    Fail "cannot replace $Target; close apiman and try again: $($_.Exception.Message)"
                }
                Start-Sleep -Milliseconds 200
            }
        }
    }

    # --- Search path -------------------------------------------------------------------------

    function Test-SearchPath([string] $SearchPath, [string] $Directory) {
        foreach ($entry in $SearchPath.Split(';')) {
            $plain = [Environment]::ExpandEnvironmentVariables($entry.Trim().Trim('"')).TrimEnd('\')
            if ($plain -and $plain -eq $Directory.TrimEnd('\')) { return $true }
        }
        return $false
    }

    # Returns the search path from the registry with its variables, for example %USERPROFILE%.
    function Get-StoredPath([Microsoft.Win32.RegistryKey] $Key) {
        return [string] $Key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    }

    # Adds the directory to the end of the user search path. All other text stays the same.
    function Add-UserPath([string] $Directory) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
        try {
            $value = Get-StoredPath $key
            $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
            if ($key.GetValueNames() -contains 'Path') { $kind = $key.GetValueKind('Path') }
            if ($value -and -not $value.EndsWith(';')) { $value += ';' }
            $key.SetValue('Path', $value + $Directory, $kind)
        } finally {
            $key.Dispose()
        }
        # This call changes nothing, but it informs the open programs of the new search path.
        [Environment]::SetEnvironmentVariable('APIMAN_INSTALL_NOTICE', $null, 'User')
    }

    # --- Start -------------------------------------------------------------------------------

    $choice = Get-Choice $Preset 'APIMAN_PRESET' 'tui'
    if (@('tui', 'headless') -cnotcontains $choice) {
        Fail "unknown preset: $choice; the valid values are tui and headless"
    }

    $wanted = Get-Choice $Version 'APIMAN_VERSION' 'latest'
    if ($wanted -cne 'latest') {
        if ($wanted -cnotmatch '\Av?([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]*[0-9A-Za-z.])?)\z') {
            Fail "invalid version: $wanted; use latest or a version such as 0.1.0"
        }
        $wanted = $Matches[1]
    }

    $base = Get-Choice $BaseUrl 'APIMAN_BASE_URL' $releases
    $address = $null
    if (-not [Uri]::TryCreate($base, [UriKind]::Absolute, [ref] $address) -or
        $base -match '\s' -or -not (Test-Address $address)) {
        Fail "invalid base address: $base; use an address such as $releases"
    }
    $base = $base.TrimEnd('/')

    $addSetting = Get-Choice '' 'APIMAN_ADD_TO_PATH' '0'
    if (@('0', '1') -cnotcontains $addSetting) {
        Fail "invalid value of APIMAN_ADD_TO_PATH: $addSetting; the valid values are 0 and 1"
    }
    $add = $AddToPath -or $addSetting -eq '1'

    if ($PSVersionTable.PSVersion -lt [Version] '5.1') {
        Fail 'this script needs Windows PowerShell 5.1 or PowerShell 7'
    }
    if ($PSVersionTable.PSVersion.Major -ge 6 -and -not $IsWindows) {
        Fail "this script is for Windows. Run this command in a shell:
  curl -fsSL $releases/latest/download/install.sh | sh"
    }

    $local = $env:LOCALAPPDATA
    if (-not $local) { $local = [Environment]::GetFolderPath('LocalApplicationData') }
    $directory = Get-Choice $InstallDir 'APIMAN_INSTALL_DIR' (Join-Path $local 'Programs\tui-apiman')
    $directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($directory)
    if ($directory.Length -gt 3) { $directory = $directory.TrimEnd('\') }
    if ($add -and $directory.Contains(';')) {
        Fail "the search path cannot contain a directory with a semicolon: $directory"
    }
    $program = Join-Path $directory 'apiman.exe'

    # OSArchitecture can be wrong in Windows PowerShell, so the registry comes first.
    $machine = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
    $processor = [string] (Get-Item -LiteralPath $machine).GetValue('PROCESSOR_ARCHITECTURE')
    if (-not $processor) {
        $processor = [string] [Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    }
    switch ($processor) {
        'AMD64' { $processor = 'x86_64' }
        'X64' { $processor = 'x86_64' }
        'ARM64' { $processor = 'aarch64' }
    }
    $target = "$processor-pc-windows-msvc"

    $work = Join-Path ([IO.Path]::GetTempPath()) ('apiman-install.' + [Guid]::NewGuid().ToString('N'))
    $staged = $null
    $protocol = [Net.ServicePointManager]::SecurityProtocol
    try {
        if ($PSVersionTable.PSVersion.Major -lt 6) {
            [Net.ServicePointManager]::SecurityProtocol = $protocol -bor [Net.SecurityProtocolType]::Tls12
            Add-Type -AssemblyName System.IO.Compression.FileSystem
        }
        [void] [IO.Directory]::CreateDirectory($work)

        # The manifest gives the version for "latest".
        $manifest = Join-Path $work 'SHA256SUMS'
        if ($wanted -ceq 'latest') {
            if (-not (Save-File "$base/latest/download/SHA256SUMS" $manifest)) {
                Fail "no release is available at $base"
            }
        } elseif (-not (Save-File "$base/download/v$wanted/SHA256SUMS" $manifest)) {
            Fail "the version $wanted does not exist; use latest or a version such as 0.1.0"
        }
        $sums = Read-Manifest $manifest
        $pattern = '\Aapiman-([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?)-(?:tui|headless)-' +
            [regex]::Escape($target) + '\.zip\z'
        $versions = @($sums.Keys | ForEach-Object { if ($_ -cmatch $pattern) { $Matches[1] } } |
                Sort-Object -Unique)
        if ($versions.Count -eq 0) {
            Fail "no package is published yet for this platform: $target
You can build apiman from the source: $sourceBuild"
        }
        if ($versions.Count -gt 1) {
            Fail 'the checksum file SHA256SUMS is malformed; the installer changed nothing'
        }
        if ($wanted -ceq 'latest') { $wanted = $versions[0] }
        $package = "apiman-$wanted-$choice-$target.zip"
        if (-not $sums.ContainsKey($package)) {
            Fail "SHA256SUMS has no entry for the package $package"
        }

        Write-Output "Downloading $package"
        $archive = Join-Path $work 'package.zip'
        if (-not (Save-File "$base/download/v$wanted/$package" $archive)) {
            Fail "cannot download $base/download/v$wanted/$package"
        }
        $expected = $sums[$package]
        $actual = Get-Checksum $archive
        if ($actual -cne $expected) {
            Fail "the checksum of $package is wrong; the installer changed nothing
  expected: $expected
  actual:   $actual"
        }
        Write-Output 'The checksum is correct'

        # Only the program leaves the package.
        $extracted = Join-Path $work 'apiman.exe'
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $entry = $zip.GetEntry('apiman.exe')
            if (-not $entry) { Fail "$package does not contain apiman.exe" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $extracted)
        } finally {
            $zip.Dispose()
        }

        if ([IO.Directory]::Exists($program)) { Fail "$program is a directory" }
        try {
            Initialize-Directory $directory
            $staged = Join-Path $directory ('.apiman-install.' + [Guid]::NewGuid().ToString('N') + '.exe')
            [IO.File]::Copy($extracted, $staged)
        } catch {
            Fail "cannot write to $directory; select a different directory with -InstallDir: $($_.Exception.Message)"
        }

        $output = Get-ProgramVersion $staged $program
        if ($output -cne "apiman $wanted") {
            Fail "the new program shows a wrong version: $output; the expected version is $wanted"
        }
        Move-Program $staged $program
        $staged = $null
        Write-Output "Installed apiman $wanted ($choice): $program"
    } finally {
        [Net.ServicePointManager]::SecurityProtocol = $protocol
        foreach ($path in @($staged, $work)) {
            for ($try = 1; $path -and $try -le 5; $try++) {
                try {
                    if ([IO.File]::Exists($path)) { [IO.File]::Delete($path) }
                    if ([IO.Directory]::Exists($path)) { [IO.Directory]::Delete($path, $true) }
                    break
                } catch {
                    # A virus scanner can hold a new file for a moment.
                    if ($try -eq 5) { [Console]::Error.WriteLine("warning: cannot delete $path") }
                    Start-Sleep -Milliseconds 200
                }
            }
        }
    }

    $first = Get-Command -Name 'apiman' -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($first -and $first.Path -ne $program) {
        [Console]::Error.WriteLine("warning: a different apiman comes first in the search path: $($first.Path)")
    }

    $userKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    $userPath = ''
    if ($userKey) {
        $userPath = Get-StoredPath $userKey
        $userKey.Dispose()
    }
    $stored = $userPath + ';' + (Get-StoredPath (Get-Item -LiteralPath $machine))
    if (-not (Test-SearchPath $stored $directory) -and $add) {
        Add-UserPath $directory
        Write-Output "Added $directory to your search path"
        $stored += ";$directory"
    }
    if (Test-SearchPath $env:Path $directory) {
        Write-Output 'Run apiman --help to start'
    } elseif (Test-SearchPath $stored $directory) {
        Write-Output 'Open a new terminal, and run apiman --help to start'
    } else {
        $quoted = $directory.Replace("'", "''")
        Write-Output "The search path does not contain $directory. For this terminal, run:"
        Write-Output "  `$env:Path = '$quoted;' + `$env:Path"
        Write-Output 'For all new terminals, run the installer again with the search path update:'
        Write-Output "  `$env:APIMAN_ADD_TO_PATH = '1'; irm $releases/latest/download/install.ps1 | iex"
    }
}
