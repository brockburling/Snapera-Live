# Keeps Cargo's build folders from growing without end.
#
# Every change of a version number makes Cargo build Snapera's own programs
# under a new code, and it never takes the old ones away: each leaves its
# program, its debug file and its half-built pieces behind, a few hundred
# megabytes to a few gigabytes at a time. Over a month of versions that came
# to more than 250 GB.
#
# This takes away what belongs to Snapera's OWN programs (Live, Create and
# the small libraries they share) from builds more than a few versions old.
# The newest ones stay, so the next build is as quick as ever, and nothing
# of the libraries Snapera uses (Bevy and the rest) is touched: those are
# the slow part to build, and they don't pile up.
#
#     clean-builds.ps1            cleans, and says in one line what went
#     clean-builds.ps1 -Show      only lists what it would take away, with sizes
#     clean-builds.ps1 -Keep 5    keeps the last 5 versions' builds (3 unless said)
#     clean-builds.ps1 -Quiet     says nothing unless something went
#
# Only ever deletes inside the Snapera folder's own build folders (snt, target and
# target\package), and there only the builds of Snapera's own programs. What
# the last run that did something took away is in claude-build\cleaned.txt.
# To start over completely, "cargo clean" does that (and the next build then
# takes its full time).
param(
    [int]$Keep = 3,
    [switch]$Show,
    [switch]$Quiet
)

$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if ($Keep -lt 1) { $Keep = 1 }

# Snapera's own programs and libraries, and where Cargo builds them.
$names = @('snapera-live', 'snapera-create', 'snapera-shared', 'snapera-sysinfo', 'snapera-vcam-shared', 'snapera-vcam')
$folders = @('snt', 'target', 'target\package' | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path $_ })

# (A name with dashes or with underscores, a dash and a build code, then a
# dot or the end: how files are named in "incremental", and by older Cargos
# everywhere.)
$either = ($names | ForEach-Object { [regex]::Escape($_); [regex]::Escape($_.Replace('-', '_')) } | Sort-Object -Unique) -join '|'
$own = [regex]("^(lib)?(?<name>$either)-(?<code>[0-9a-z]{8,})(\.|$)")

function Size-Of($item) {
    if ($item.PSIsContainer) {
        $sum = (Get-ChildItem -LiteralPath $item.FullName -Recurse -Force -File | Measure-Object -Property Length -Sum).Sum
        if ($sum) { return [long]$sum } else { return [long]0 }
    }
    return [long]$item.Length
}

# Every build found: what it's a build of (Kind), how many of those stay
# (Stay), how new it is, and its files and folders.
$builds = New-Object System.Collections.ArrayList

# The folders builds are made in: one or two levels down, with a "build"
# folder (debug, release, and the same under a target's name).
$places = @{}
foreach ($folder in $folders) {
    foreach ($one in Get-ChildItem -LiteralPath $folder -Directory -Force) {
        foreach ($place in @($one) + @(Get-ChildItem -LiteralPath $one.FullName -Directory -Force)) {
            if (Test-Path (Join-Path $place.FullName 'build')) { $places[$place.FullName] = $true }
        }
    }
}
foreach ($place in $places.Keys) {
    # Newer Cargos (1.100 on this PC): build\<program>\<code>\, with what it
    # is in the names in "fingerprint" and what was made in "out".
    foreach ($name in $names) {
        $here = Join-Path $place ('build\' + $name)
        if (-not (Test-Path $here)) { continue }
        foreach ($item in Get-ChildItem -LiteralPath $here -Directory -Force) {
            if ($item.Name -notmatch '^[0-9a-f]{16}$') { continue }
            $kind = 'unfinished'
            $newest = $item.LastWriteTime
            $marks = @(Get-ChildItem -LiteralPath (Join-Path $item.FullName 'fingerprint') -Force -File)
            if ($marks.Count -gt 0) {
                $newest = [datetime]::MinValue
                foreach ($mark in $marks) {
                    if ($mark.LastWriteTime -gt $newest) { $newest = $mark.LastWriteTime }
                    if ($mark.Extension -eq '.json') { $kind = $mark.BaseName }
                }
            }
            # A program built and the same one only checked are two builds
            # of one version. (Libraries are built one way for Live and
            # another for Create: twice as many stay. They're small.)
            $stay = $Keep * 2
            if ($kind -match '^(test-)?bin-') {
                $stay = $Keep
                if (@(Get-ChildItem -LiteralPath (Join-Path $item.FullName 'out') -Force -File | Where-Object { $_.Extension -eq '.exe' }).Count -eq 0) { $kind += ' (checked)' }
            }
            [void]$builds.Add(@{ Kind = "$here $kind"; Stay = $stay; Newest = $newest; Here = $here; Items = @($item) })
        }
    }
    # The half-built pieces kept for quicker building, and everything that
    # older Cargos made: files and folders named after the program. (One
    # version makes up to four: the program, its tests, and both checked.)
    $kinds = @('incremental')
    if (Test-Path (Join-Path $place 'deps')) { $kinds += @('deps', '.fingerprint', 'build') }
    foreach ($kind in $kinds) {
        $here = Join-Path $place $kind
        if (-not (Test-Path $here)) { continue }
        $found = @{}
        foreach ($item in Get-ChildItem -LiteralPath $here -Force) {
            $match = $own.Match($item.Name)
            if (-not $match.Success) { continue }
            $name = $match.Groups['name'].Value.Replace('-', '_')
            $key = $name + '-' + $match.Groups['code'].Value
            if (-not $found.ContainsKey($key)) { $found[$key] = @{ Kind = "$here $name"; Stay = $Keep * 4; Newest = [datetime]::MinValue; Here = $here; Items = @() } }
            $found[$key].Items += $item
            if ($item.LastWriteTime -gt $found[$key].Newest) { $found[$key].Newest = $item.LastWriteTime }
        }
        foreach ($build in $found.Values) { [void]$builds.Add($build) }
    }
}

# Of each kind, the newest stay; the rest go.
$gone = 0
$bytes = [long]0
$lines = New-Object System.Collections.ArrayList
$kept = @{}
foreach ($build in @($builds | Sort-Object { $_.Newest } -Descending)) {
    $kept[$build.Kind] = 1 + [int]$kept[$build.Kind]
    if ($kept[$build.Kind] -le $build.Stay) { continue }
    foreach ($item in $build.Items) {
        # (Never anything outside the build folder it was found in.)
        if (-not $item.FullName.StartsWith($build.Here + '\')) { continue }
        $size = Size-Of $item
        if (-not $Show) {
            Remove-Item -LiteralPath $item.FullName -Recurse -Force
            if (Test-Path -LiteralPath $item.FullName) { continue }
        }
        $bytes += $size
        $gone += 1
        [void]$lines.Add(("  {0,9:N1} MB  {1}  ({2:yyyy-MM-dd})" -f ($size / 1MB), $item.FullName, $build.Newest))
    }
}

if ($Show) {
    $said = "Would take away {0} files and folders, {1:N1} GB, from: {2}. The last {3} versions' builds stay. Nothing was deleted." -f $gone, ($bytes / 1GB), ($folders -join ', '), $Keep
    $lines | ForEach-Object { Write-Host $_ }
} else {
    $said = "Old builds cleaned up: {0} files and folders, {1:N1} GB (the last {2} versions' builds stay)." -f $gone, ($bytes / 1GB), $Keep
}
if ($Show -or $gone -gt 0 -or -not $Quiet) { Write-Host $said }
$notes = Join-Path $root 'claude-build'
if (($Show -or $gone -gt 0) -and (Test-Path $notes)) {
    Set-Content -Path (Join-Path $notes 'cleaned.txt') -Value (@("{0:yyyy-MM-dd HH:mm}  {1}" -f (Get-Date), $said) + @($lines)) -Encoding ascii
}
