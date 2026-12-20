[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Target,
    [Parameter(Mandatory)] [string] $Repo,
    [Parameter(Mandatory)] [string] $RemotePath,
    [Parameter(Mandatory)] [string] $Package,
    [string] $Example,
    [Parameter(Mandatory)] [string] $Scenario,
    [Parameter(Mandatory)] [string] $ScenarioEnv,
    [string] $CaptureEnv,
    [string] $ReceiptEnv,
    [hashtable] $ExtraEnv = @{},
    [Parameter(Mandatory)] [ValidateSet('linux', 'macos')] [string] $Platform,
    [ValidateSet('release', 'debug')] [string] $CargoProfile = 'release',
    [string] $Out,
    [string] $IngestBin,
    [string] $IngestStore,
    [string] $IngestDevice = $env:COMPUTERNAME,
    [string] $IngestDataRoot
)

$ErrorActionPreference = 'Stop'

function Step($message) { Write-Host "==> $message" -ForegroundColor Cyan }
function Note($message) { Write-Host "    $message" -ForegroundColor DarkGray }
function Warn($message) { Write-Host "    $message" -ForegroundColor Yellow }
function Fail($message) { Write-Host "!!! $message" -ForegroundColor Red; exit 1 }

function Sh($value) { "'" + ($value -replace "'", "'\''") + "'" }

function Invoke-Remote($command) {
    $output = & ssh -o BatchMode=yes -o ConnectTimeout=10 $Target $command 2>&1
    [pscustomobject]@{ Output = ($output -join "`n").Trim(); Code = $LASTEXITCODE }
}

$stamp = Get-Date -Format 'yyyy-MM-dd_HHmmss'
$hostLabel = ($Target -split '@')[-1]
if (-not $Out) {
    $Out = Join-Path $PSScriptRoot "../../../testing/$Repo/$hostLabel-$stamp"
}

Step "Preflight: $Target ($Platform)"

$agent = if ($IsWindows -or $null -eq $IsWindows) {
    Test-Path '\\.\pipe\openssh-ssh-agent'
} else {
    [bool]$env:SSH_AUTH_SOCK
}
if ($agent) { Note 'ssh agent: present (personae-agent serves vault SSH slots here)' }
else { Warn 'ssh agent: none found; ssh will fall back to on-disk keys' }

$probe = Invoke-Remote 'uname -sr && id -u'
if ($probe.Code -ne 0) { Fail "cannot reach $Target : $($probe.Output)" }
$probeLines = $probe.Output -split "`n"
$remoteOs = $probeLines[0].Trim()
$remoteUid = $probeLines[-1].Trim()
Note "remote: $remoteOs (uid $remoteUid)"

$head = Invoke-Remote "cd $(Sh $RemotePath) && git rev-parse HEAD && git status --porcelain | wc -l"
if ($head.Code -ne 0) { Fail "no checkout at $RemotePath : $($head.Output)" }
$headLines = $head.Output -split "`n"
$remoteCommit = $headLines[0].Trim()
$remoteDirty = [int]($headLines[-1].Trim())
Note "commit: $remoteCommit$(if ($remoteDirty -gt 0) { " (+$remoteDirty dirty files)" })"
if ($remoteDirty -gt 0) {
    Warn 'the remote checkout is dirty; the receipt is not attributable to a commit alone'
}

if ($Platform -eq 'linux') {
    $session = Invoke-Remote @'
for v in WAYLAND_DISPLAY DISPLAY XDG_RUNTIME_DIR XDG_SESSION_TYPE; do
  printf '%s=%s\n' "$v" "$(systemctl --user show-environment 2>/dev/null | sed -n "s/^$v=//p")"
done
'@
    $sessionVars = @{}
    foreach ($line in ($session.Output -split "`n")) {
        if ($line -match '^([A-Z_]+)=(.*)$') { $sessionVars[$Matches[1]] = $Matches[2] }
    }
    if (-not ($sessionVars['WAYLAND_DISPLAY'] -or $sessionVars['DISPLAY'])) {
        Fail @"
no graphical session found for $Target.
The user must be logged in at the machine's own screen, and the systemd user
manager must know about it. Log in there, then retry. (This is checked rather
than assumed because a headed run with no display draws nothing and still
exits 0 — the receipt would claim a frame that never existed.)
"@
    }
    $sessionKind = if ($sessionVars['WAYLAND_DISPLAY']) { "wayland ($($sessionVars['WAYLAND_DISPLAY']))" }
                   else { "x11 ($($sessionVars['DISPLAY']))" }
    Note "session: $sessionKind"
} else {
    $console = Invoke-Remote 'stat -f%Su /dev/console'
    $sshUser = ($Target -split '@')[0]
    if ($console.Output.Trim() -ne $sshUser) {
        Fail @"
the console user on $hostLabel is '$($console.Output.Trim())', not '$sshUser'.
A GUI can only be launched into the Aqua session of the logged-in console
user. Log in as $sshUser at the machine, then retry.
"@
    }
    Note "session: aqua (console user $sshUser)"
}

$remoteOut = "/tmp/receipt-$Repo-$stamp"
$remoteReceipt = "$remoteOut/receipt.txt"

$envPairs = [ordered]@{}
$envPairs[$ScenarioEnv] = "$RemotePath/$Scenario"
if ($CaptureEnv) { $envPairs[$CaptureEnv] = $remoteOut }
if ($ReceiptEnv) { $envPairs[$ReceiptEnv] = $remoteReceipt }
foreach ($key in $ExtraEnv.Keys) { $envPairs[$key] = $ExtraEnv[$key] }

$envAssignments = ($envPairs.GetEnumerator() | ForEach-Object {
    "$($_.Key)=$(Sh $_.Value)"
}) -join ' '

$cargoArgs = if ($Example) { "-p $Package --example $Example" } else { "-p $Package" }
$profileFlag = if ($CargoProfile -eq 'release') { '--release ' } else { '' }
$runLine = "cargo run $profileFlag$cargoArgs"

$setenvTokens = ($envPairs.GetEnumerator() | ForEach-Object {
    Sh "--setenv=$($_.Key)=$($_.Value)"
}) -join ' '
$attached = if ($Platform -eq 'linux') {
    "systemd-run --user --wait --collect --pipe --working-directory=$(Sh $RemotePath) " +
    "--setenv=RUST_BACKTRACE=1 $setenvTokens"
} else { $null }

$cargoPath = 'export PATH="$HOME/.cargo/bin:$PATH"; '

$remoteCommand = if ($Platform -eq 'linux') {
    "mkdir -p $(Sh $remoteOut) && cd $(Sh $RemotePath) && $cargoPath$attached -- $runLine"
} else {
    "mkdir -p $(Sh $remoteOut) && cd $(Sh $RemotePath) && " +
    "$cargoPath env $envAssignments RUST_BACKTRACE=1 $runLine"
}

Step 'Building and running the scenario on the remote screen'
Note "scenario: $Scenario"
Note "artifacts: $remoteOut"
$run = Invoke-Remote $remoteCommand
$runCode = $run.Code
if ($runCode -eq 0) { Note 'run: exit 0' } else { Warn "run: exit $runCode" }

Step 'Fetching artifacts'
$listing = Invoke-Remote "ls -1 $(Sh $remoteOut) 2>/dev/null | wc -l"
$artifactCount = [int]($listing.Output.Trim())
if ($artifactCount -eq 0) {
    Fail @"
the run produced no artifacts in $remoteOut (exit $runCode).
Nothing is being copied back, because an empty receipt directory is a failed
run, not a passing one. The run's output was:

$($run.Output)
"@
}

New-Item -ItemType Directory -Force -Path $Out | Out-Null
& scp -q -r "${Target}:$remoteOut" $Out
if ($LASTEXITCODE -ne 0) { Fail 'scp failed' }
$landed = Join-Path $Out (Split-Path $remoteOut -Leaf)
if (Test-Path $landed) {
    Get-ChildItem -Force $landed | Move-Item -Destination $Out -Force
    Remove-Item $landed -Recurse -Force
}
$fetched = Get-ChildItem -Recurse -File $Out
Note "fetched $($fetched.Count) file(s) to $Out"

$manifest = [ordered]@{
    repo         = $Repo
    package      = $Package
    example      = $Example
    scenario     = $Scenario
    target       = $Target
    platform     = $Platform
    profile      = $CargoProfile
    remote_os    = $remoteOs
    remote_path  = $RemotePath
    remote_commit = $remoteCommit
    remote_dirty = $remoteDirty
    session      = if ($Platform -eq 'linux') { $sessionKind } else { 'aqua' }
    ran_at_utc   = (Get-Date).ToUniversalTime().ToString('o')
    exit_code    = $runCode
    env          = $envPairs
    artifacts    = @($fetched | ForEach-Object {
        [ordered]@{
            name   = $_.Name
            bytes  = $_.Length
            sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower()
        }
    })
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Out 'manifest.json')

$run.Output | Set-Content (Join-Path $Out 'run.log')

Step 'Summary'
Note "$Repo on $hostLabel ($remoteOs)"
Note "commit $($remoteCommit.Substring(0, 12))$(if ($remoteDirty -gt 0) { ' + local edits' })"
foreach ($file in $fetched | Sort-Object Name) { Note "  $($file.Name) ($($file.Length) bytes)" }

$appReceipt = Get-ChildItem $Out -Filter '*.receipt' -ErrorAction SilentlyContinue |
    Select-Object -First 1
if ($appReceipt) {
    Write-Host ''
    Get-Content $appReceipt.FullName | ForEach-Object { Write-Host "    $_" }
}

if ($IngestBin) {
    Step 'Ingesting into the personal graph'
    if (-not $IngestStore) { Fail '-IngestBin needs -IngestStore' }
    if (-not (Test-Path $IngestBin)) {
        Fail "no receipt_ingest at $IngestBin (cargo build -p graphshell --features personal-sync --bin receipt_ingest)"
    }
    $ingestArgs = @('--dir', $Out, '--store', $IngestStore, '--device', $IngestDevice)
    if ($IngestDataRoot) { $ingestArgs += @('--data-root', $IngestDataRoot) }
    $ingest = & $IngestBin @ingestArgs 2>&1
    if ($LASTEXITCODE -eq 0) {
        $ingest | ForEach-Object { Note $_ }
    } else {
        Warn "ingest failed (exit $LASTEXITCODE); the receipt is still in $Out"
        $ingest | ForEach-Object { Warn $_ }
    }
}

Write-Host ''
if ($runCode -ne 0) {
    Warn "the run exited $runCode — artifacts were kept, but this is not a pass"
    exit $runCode
}
Write-Host "Receipt in $Out" -ForegroundColor Green
if (-not $IngestBin) {
    Write-Host "Pass -IngestBin/-IngestStore to file it in the personal graph." -ForegroundColor DarkGray
}
