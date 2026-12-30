$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("fc-verify-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir | Out-Null

try {
    Write-Host "==> 1/6 Cargo workspace clippy & tests"
    cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace failed" }

    Write-Host "==> 2/6 Build focuscut-cli (release)"
    cargo build --release -p focuscut-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $Cli = Join-Path (Get-Location) "target\release\focuscut-cli.exe"

    Write-Host "==> 3/6 CLI 18-subcommand contract checks"
    $Help = & $Cli --help | Out-String
    $Cmds = @(
        "make-sample", "inspect", "validate", "measure-sync", "measure-cuts",
        "transcribe", "rough-cut", "export", "context", "plan", "audit",
        "subtitles", "chapters", "idle", "frame", "storyboard", "cut-preview", "declare-click"
    )
    foreach ($c in $Cmds) {
        if ($Help -notmatch [regex]::Escape($c)) {
            throw "Missing subcommand in --help: $c"
        }
    }
    & $Cli rough-cut --project $TmpDir --account __focuscut_missing_key__ *> $null
    if ($LASTEXITCODE -eq 0) { throw "online rough-cut must fail without API key" }

    Write-Host "==> 4/6 Synthetic sample pipeline & real FFmpeg exports"
    $P = Join-Path $TmpDir "sample.focuscut"
    & $Cli make-sample --out $P | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "make-sample failed" }

    $Before = Get-ChildItem (Join-Path $P "media") -File | Sort-Object Name | ForEach-Object {
        "$($_.Name):$( (Get-FileHash $_.FullName -Algorithm SHA256).Hash )"
    } | Out-String

    foreach ($args in @(
        @("inspect", "--project", $P),
        @("validate", "--project", $P),
        @("measure-sync", "--project", $P),
        @("measure-cuts", "--project", $P),
        @("transcribe", "--project", $P, "--engine", "silence"),
        @("context", "--project", $P),
        @("audit", "--project", $P),
        @("subtitles", "--project", $P, "--clean", "--srt", "--out", (Join-Path $P "derived\test.srt")),
        @("chapters", "--project", $P, "--format", "youtube"),
        @("idle", "--project", $P),
        @("frame", "--project", $P, "--source-ms", "1000", "--out", (Join-Path $P "derived\f.png")),
        @("storyboard", "--project", $P, "--from-ms", "0", "--to-ms", "6000", "--every-ms", "2000", "--out", (Join-Path $P "derived\sb.png")),
        @("cut-preview", "--project", $P, "--cut-index", "0", "--out", (Join-Path $P "derived\seam.wav")),
        @("export", "--project", $P, "--format", "fcpxml", "--out", (Join-Path $P "derived\out.fcpxml"), "--measure"),
        @("export", "--project", $P, "--format", "srt", "--out", (Join-Path $P "derived\out.srt"), "--measure"),
        @("export", "--project", $P, "--format", "gif", "--out", (Join-Path $P "derived\out.gif"), "--measure"),
        @("export", "--project", $P, "--format", "mp4", "--preset", "1080p", "--normalize-loudness", "--out", (Join-Path $P "derived\out.mp4"), "--measure")
    )) {
        & $Cli @args | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "CLI failed: $($args -join ' ')" }
    }

    Push-Location $TmpDir
    try {
        & $Cli export --project $P --format srt --out bare_out.srt | Out-Null
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path "bare_out.srt")) {
            throw "bare filename export failed"
        }
    } finally {
        Pop-Location
    }

    $Streams = & ffprobe -v error -show_entries stream=codec_type -of default=noprint_wrappers=1:nokey=1 (Join-Path $P "derived\out.mp4") | Out-String
    if ($Streams -notmatch "video" -or $Streams -notmatch "audio") {
        throw "Exported MP4 missing video or audio stream: $Streams"
    }

    $After = Get-ChildItem (Join-Path $P "media") -File | Sort-Object Name | ForEach-Object {
        "$($_.Name):$( (Get-FileHash $_.FullName -Algorithm SHA256).Hash )"
    } | Out-String
    if ($Before -ne $After) { throw "media/ files modified during pipeline!" }

    # Tampered expected.json must fail measure-sync
    $ExpPath = Join-Path $P "expected.json"
    $Exp = Get-Content $ExpPath -Raw | ConvertFrom-Json
    $Exp.startOffsetsUs.t_ios = 999999
    $Exp | ConvertTo-Json -Depth 10 | Set-Content $ExpPath -Encoding UTF8
    & $Cli measure-sync --project $P *> $null
    if ($LASTEXITCODE -eq 0) { throw "tampered expected.json should fail measure-sync" }

    Write-Host "==> 5/5 Frontend typecheck, tests, and build"
    Push-Location frontend
    try {
        npm run typecheck
        if ($LASTEXITCODE -ne 0) { throw "tsc failed" }
        npm test
        if ($LASTEXITCODE -ne 0) { throw "vitest failed" }
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "vite build failed" }
    } finally {
        Pop-Location
    }

    Write-Host "==> 6/6 Source file size hygiene check (<= 400 lines)"
    $LongFiles = Get-ChildItem -Path crates, src-tauri, frontend\src -Recurse -File -Include *.rs,*.ts,*.tsx |
        ForEach-Object {
            $lines = (Get-Content $_.FullName | Measure-Object -Line).Lines
            if ($lines -gt 400) { "$lines $($_.FullName)" }
        }
    if ($LongFiles) {
        throw "Source files exceed 400 lines:`n$($LongFiles -join "`n")"
    }

    Write-Host "ALL WINDOWS CHECKS PASSED"
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
