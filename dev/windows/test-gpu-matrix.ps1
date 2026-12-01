#Requires -Version 7.0
<#
.SYNOPSIS
    Local Windows GPU/mpv matrix verification script for jellium-desktop.

.DESCRIPTION
    Runs two isolated test phases without touching your user profile:
      1. Standalone mpv hardware decode & VO matrix (d3d11va, d3d12va, vulkan,
         software, HDR/deband/smooth-motion) using third_party/mpv/build/mpv.exe.
      2. Full jellium-desktop.exe smoke matrix with isolated --config-dir and
         --cache-dir, verifying D3D12 overlay creation, CEF shared-texture
         import, d3d11-adapter alignment, shader cache creation, new Lot 2
         settings, clean shutdown, and zero GPU device-loss errors.
#>
[CmdletBinding()]
param(
    [switch]$SkipMpvDecode,
    [switch]$SkipAppSmoke,
    [int]$TimeoutSec = 25,
    [string]$SampleVideo = '',
    [switch]$KeepLogs
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$AppExe = Join-Path $RepoRoot 'build\jellium-desktop.exe'
$MpvExe = Join-Path $RepoRoot 'third_party\mpv\build\mpv.exe'
$MpvLibDir = Join-Path $RepoRoot 'third_party\mpv-install\lib'

$RunStamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$WorkDir = Join-Path $env:TEMP "jellium-gpu-matrix-$RunStamp"
New-Item -Force -ItemType Directory $WorkDir | Out-Null

$Results = [System.Collections.Generic.List[object]]::new()

Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;

public static class JfnWin32Close {
    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    private const uint WM_SYSCOMMAND = 0x0112;
    private const int SC_CLOSE = 0xF060;

    public static bool PostCloseToVisibleWindow(int pid) {
        bool posted = false;
        EnumWindows((hWnd, lParam) => {
            GetWindowThreadProcessId(hWnd, out uint winPid);
            if (winPid == (uint)pid && IsWindowVisible(hWnd)) {
                var sb = new StringBuilder(128);
                GetWindowText(hWnd, sb, 128);
                if (sb.ToString() == "Jellium Desktop") {
                    // WM_SYSCOMMAND/SC_CLOSE mirrors clicking the window's X button
                    // (DefWindowProc invokes SendMessage(WM_CLOSE), firing WH_CALLWNDPROCRET).
                    PostMessage(hWnd, WM_SYSCOMMAND, (IntPtr)SC_CLOSE, IntPtr.Zero);
                    posted = true;
                }
            }
            return true;
        }, IntPtr.Zero);
        return posted;
    }
}
"@

function Add-Result {
    param(
        [string]$Phase,
        [string]$Case,
        [bool]$Passed,
        [string]$Backend,
        [string]$Hwdec,
        [string]$MemoryMB,
        [string]$Detail
    )
    $Results.Add([pscustomobject]@{
        Phase    = $Phase
        Case     = $Case
        Status   = if ($Passed) { 'PASS' } else { 'FAIL' }
        Backend  = $Backend
        Hwdec    = $Hwdec
        MemoryMB = $MemoryMB
        Detail   = $Detail
    })
}

function Get-OrCreateSampleVideo {
    if ($SampleVideo -and (Test-Path $SampleVideo)) {
        return (Resolve-Path $SampleVideo).Path
    }
    $ffmpeg = Get-Command ffmpeg -ErrorAction SilentlyContinue
    if (-not $ffmpeg) {
        return $null
    }
    $clip = Join-Path $WorkDir 'sample-1080p-h264.mp4'
    Write-Host "Generating 2s 1080p H.264 sample clip via ffmpeg..." -ForegroundColor Cyan
    & $ffmpeg.Source -y -loglevel error `
        -f lavfi -i "testsrc2=size=1920x1080:rate=30:duration=2" `
        -c:v libx264 -pix_fmt yuv420p -preset ultrafast $clip
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $clip)) {
        return $null
    }
    return $clip
}

# ==============================================================================
# Phase 1: Standalone mpv.exe decode + VO matrix
# ==============================================================================
if (-not $SkipMpvDecode) {
    if (-not (Test-Path $MpvExe)) {
        Write-Warning "Skipping Phase 1: $MpvExe not found (run 'just build' first)."
    } else {
        $clip = Get-OrCreateSampleVideo
        if (-not $clip) {
            Write-Warning "Skipping Phase 1: no -SampleVideo provided and ffmpeg not found in PATH."
        } else {
            Write-Host "`n=== Phase 1: Standalone mpv GPU/hwdec matrix ===" -ForegroundColor Cyan
            $mpvCases = @(
                @{
                    Name          = 'mpv-d3d11-d3d11va'
                    Args          = @('--vo=gpu-next', '--gpu-api=d3d11', '--hwdec=d3d11va')
                    ExpectApi     = 'd3d11'
                    ExpectHwdec   = 'd3d11va'
                },
                @{
                    Name          = 'mpv-d3d11-d3d12va-copy'
                    Args          = @('--vo=gpu-next', '--gpu-api=d3d11', '--hwdec=d3d12va-copy')
                    ExpectApi     = 'd3d11'
                    ExpectHwdec   = 'd3d12va-copy'
                },
                @{
                    Name          = 'mpv-vulkan-vulkan'
                    Args          = @('--vo=gpu-next', '--gpu-api=vulkan', '--hwdec=vulkan')
                    ExpectApi     = 'vulkan'
                    ExpectHwdec   = 'vulkan'
                },
                @{
                    Name          = 'mpv-d3d11-software'
                    Args          = @('--vo=gpu-next', '--gpu-api=d3d11', '--hwdec=no')
                    ExpectApi     = 'd3d11'
                    ExpectHwdec   = 'none'
                },
                @{
                    Name          = 'mpv-d3d11-hdr-deband-smooth'
                    Args          = @(
                        '--vo=gpu-next', '--gpu-api=d3d11', '--hwdec=d3d11va',
                        '--target-colorspace-hint=yes', '--deband=yes',
                        '--video-sync=display-resample', '--interpolation=yes', '--tscale=oversample'
                    )
                    ExpectApi     = 'd3d11'
                    ExpectHwdec   = 'd3d11va'
                }
            )

            $prevPath = $env:PATH
            try {
                if (Test-Path $MpvLibDir) {
                    $env:PATH = "$MpvLibDir;$prevPath"
                }
                foreach ($c in $mpvCases) {
                    $logFile = Join-Path $WorkDir "$($c.Name).log"
                    $shaderDir = Join-Path $WorkDir "$($c.Name)-shaders"
                    New-Item -Force -ItemType Directory $shaderDir | Out-Null

                    $mpvArgs = @(
                        '--no-config',
                        '--frames=45',
                        '--audio=no',
                        '--osd-level=0',
                        '--force-window=yes',
                        "--gpu-shader-cache-dir=$shaderDir",
                        '--msg-level=vo=v,vd=v,cplayer=v'
                    ) + $c.Args + @($clip)

                    $sw = [System.Diagnostics.Stopwatch]::StartNew()
                    $proc = Start-Process -FilePath $MpvExe -ArgumentList $mpvArgs `
                        -RedirectStandardOutput $logFile `
                        -RedirectStandardError "$logFile.err" `
                        -PassThru -NoNewWindow
                    $exited = $proc.WaitForExit($TimeoutSec * 1000)
                    $sw.Stop()
                    if (-not $exited) {
                        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                    }

                    $log = ''
                    if (Test-Path $logFile) { $log += (Get-Content $logFile -Raw -ErrorAction SilentlyContinue) }
                    if (Test-Path "$logFile.err") { $log += "`n" + (Get-Content "$logFile.err" -Raw -ErrorAction SilentlyContinue) }

                    $actualHwdec = if ($log -match 'Using hardware decoding \(([^)]+)\)') { $Matches[1] } else { 'software' }
                    $actualApi = if ($log -match 'Initialized GPU context ''([^'']+)''') {
                        $Matches[1]
                    } elseif ($log -match 'Using Direct3D 11') {
                        'd3d11'
                    } elseif ($log -match 'Initialized Vulkan|vk_inst|vulkan') {
                        'vulkan'
                    } else {
                        'unknown'
                    }

                    $issues = [System.Collections.Generic.List[string]]::new()
                    if (-not $exited) { $issues.Add("timeout (${TimeoutSec}s)") }
                    elseif ($proc.ExitCode -ne 0) { $issues.Add("exit=$($proc.ExitCode)") }
                    if ($c.ExpectHwdec -eq 'none') {
                        if ($actualHwdec -ne 'software') { $issues.Add("expected software, got $actualHwdec") }
                    } else {
                        if ($actualHwdec -notlike "$($c.ExpectHwdec)*") {
                            $issues.Add("expected hwdec $($c.ExpectHwdec), got $actualHwdec")
                        }
                    }
                    if ($log -match 'Error opening/initializing the selected video_out|Failed to initialize VO') {
                        $issues.Add('VO init failed')
                    }

                    $ok = ($issues.Count -eq 0)
                    $detail = if ($ok) { "$($sw.ElapsedMilliseconds)ms" } else { $issues -join '; ' }
                    Add-Result -Phase 'mpv' -Case $c.Name -Passed $ok -Backend $actualApi -Hwdec $actualHwdec -MemoryMB '-' -Detail $detail
                }
            } finally {
                $env:PATH = $prevPath
            }
        }
    }
}

# ==============================================================================
# Phase 2: Full jellium-desktop.exe isolated GPU smoke matrix
# ==============================================================================
if (-not $SkipAppSmoke) {
    if (-not (Test-Path $AppExe)) {
        Write-Error "$AppExe not found. Run 'just build' first."
    }

    Write-Host "`n=== Phase 2: Full jellium-desktop GPU smoke matrix ===" -ForegroundColor Cyan

    $appCases = @(
        @{
            Name              = 'app-d3d11-default'
            Hwdec             = 'auto'
            ExtraArgs         = @()
            MpvConf           = ''
            SettingsJson      = '{}'
            ExpectShared      = $true
            ExpectLogPatterns = @('d3d11-adapter=(?!auto\b)', 'hdr=auto', 'deband=false', 'smooth-motion=false', 'cache=default')
        },
        @{
            Name              = 'app-d3d11-d3d12va-copy'
            Hwdec             = 'd3d12va'
            ExtraArgs         = @()
            MpvConf           = ''
            SettingsJson      = '{}'
            ExpectShared      = $true
            ExpectLogPatterns = @('hwdec=d3d12va-copy gpu-api=auto')
        },
        @{
            Name              = 'app-vulkan'
            Hwdec             = 'vulkan'
            ExtraArgs         = @()
            MpvConf           = ''
            SettingsJson      = '{}'
            ExpectShared      = $true
            ExpectLogPatterns = @('hwdec=vulkan gpu-api=vulkan')
        },
        @{
            Name              = 'app-lot2-hdr-deband-smooth-cache'
            Hwdec             = 'd3d11va'
            ExtraArgs         = @()
            MpvConf           = ''
            SettingsJson      = '{"hdrMode":"enabled","deband":true,"smoothMotion":true,"demuxerCacheSize":"512"}'
            ExpectShared      = $true
            ExpectLogPatterns = @('hdr=yes', 'deband=true', 'smooth-motion=true', 'cache=512MiB')
        },
        @{
            Name              = 'app-no-gpu-compositing'
            Hwdec             = 'no'
            ExtraArgs         = @('--disable-gpu-compositing')
            MpvConf           = ''
            SettingsJson      = '{}'
            ExpectShared      = $false
            ExpectLogPatterns = @('hwdec=no', '\[cef-shared-import\] status=disabled \(disable-gpu-compositing\)')
        }
    )

    $basePort = 19222
    for ($i = 0; $i -lt $appCases.Count; $i++) {
        $c = $appCases[$i]
        $port = $basePort + $i
        $caseDir = Join-Path $WorkDir $c.Name
        $cfgDir = Join-Path $caseDir 'cfg'
        $cacheDir = Join-Path $caseDir 'cache'
        $mpvDir = Join-Path $cfgDir 'mpv'
        $logFile = Join-Path $caseDir 'run.log'
        New-Item -Force -ItemType Directory $mpvDir, $cacheDir | Out-Null

        if ($c.MpvConf) {
            Set-Content -Path (Join-Path $mpvDir 'mpv.conf') -Value $c.MpvConf -NoNewline
        }
        if ($c.SettingsJson -and $c.SettingsJson -ne '{}') {
            Set-Content -Path (Join-Path $cfgDir 'settings.json') -Value $c.SettingsJson -NoNewline
        }

        $appArgs = @(
            '--config-dir', $cfgDir,
            '--cache-dir', $cacheDir,
            '--log-level', 'debug,mpv=v',
            '--log-file', $logFile,
            '--hwdec', $c.Hwdec,
            '--remote-debug-port', $port.ToString()
        ) + $c.ExtraArgs

        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $proc = Start-Process -FilePath $AppExe -ArgumentList $appArgs -PassThru

        $ready = $false
        $peakWsMB = 0.0
        $deadline = (Get-Date).AddSeconds($TimeoutSec)
        while ((Get-Date) -lt $deadline) {
            if ($proc.HasExited) { break }
            try {
                $proc.Refresh()
                $ws = [math]::Round($proc.WorkingSet64 / 1MB, 1)
                if ($ws -gt $peakWsMB) { $peakWsMB = $ws }
            } catch {}

            if (Test-Path $logFile) {
                $content = Get-Content $logFile -Raw -ErrorAction SilentlyContinue
                if ($content -and $content.Contains('Platform init ok') -and $content.Contains('CefInitialize returned ok')) {
                    try {
                        $null = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json/version" -TimeoutSec 1 -ErrorAction Stop
                        $ready = $true
                        break
                    } catch {}
                }
            }
            Start-Sleep -Milliseconds 250
        }
        $bootMs = $sw.ElapsedMilliseconds

        # Let a couple overlay frames present before clean shutdown.
        if ($ready -and -not $proc.HasExited) {
            Start-Sleep -Milliseconds 700
            try {
                $proc.Refresh()
                $ws = [math]::Round($proc.WorkingSet64 / 1MB, 1)
                if ($ws -gt $peakWsMB) { $peakWsMB = $ws }
            } catch {}
        }

        $cleanExit = $false
        if (-not $proc.HasExited) {
            if (-not [JfnWin32Close]::PostCloseToVisibleWindow($proc.Id)) {
                $null = $proc.CloseMainWindow()
            }
            if ($proc.WaitForExit(10000)) {
                $cleanExit = ($proc.ExitCode -eq 0)
            } else {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                $null = $proc.WaitForExit(3000)
            }
        } else {
            $cleanExit = ($proc.ExitCode -eq 0)
        }

        # Give log writer a brief beat to flush on process exit.
        Start-Sleep -Milliseconds 150
        $log = if (Test-Path $logFile) { Get-Content $logFile -Raw -ErrorAction SilentlyContinue } else { '' }

        $issues = [System.Collections.Generic.List[string]]::new()
        if (-not $ready) { $issues.Add("boot not ready within ${TimeoutSec}s") }
        if (-not $cleanExit) { $issues.Add("unclean exit (code=$($proc.ExitCode))") }
        if (-not ($log -match '\[overlay-d3d12\]: device generation 1 created on "([^"]+)"')) {
            $issues.Add('overlay-d3d12 device not logged')
            $overlayAdapter = 'missing'
        } else {
            $overlayAdapter = $Matches[1]
        }
        if ($c.ExpectShared) {
            if (-not $log.Contains('can_import_shared=true')) { $issues.Add('can_import_shared!=true') }
            if (-not $log.Contains('[cef-shared-import] status=enabled')) { $issues.Add('cef-shared-import not enabled') }
        }
        if (-not (Test-Path (Join-Path $cacheDir 'mpv-shaders'))) {
            $issues.Add('mpv-shaders cache dir not created')
        }
        if ($log -match 'DEVICE LOST|DXGI_ERROR_DEVICE_REMOVED|application restart required') {
            $issues.Add('GPU device loss error in log')
        }
        foreach ($pat in $c.ExpectLogPatterns) {
            if (-not ($log -match $pat)) {
                $issues.Add("missing pattern '$pat'")
            }
        }

        $ok = ($issues.Count -eq 0)
        $detail = if ($ok) { "${bootMs}ms | $overlayAdapter" } else { $issues -join '; ' }
        Add-Result -Phase 'app' -Case $c.Name -Passed $ok `
            -Backend ($(if ($c.ExpectShared) { 'd3d12+shared' } else { 'd3d12+cpu-cef' })) `
            -Hwdec $c.Hwdec -MemoryMB "$peakWsMB" -Detail $detail
    }
}

Write-Host "`n================ GPU / mpv Matrix Summary ================" -ForegroundColor Cyan
$Results | Format-Table -AutoSize Phase, Case, Status, Backend, Hwdec, MemoryMB, Detail

$failed = @($Results | Where-Object { $_.Status -eq 'FAIL' })
if ($failed.Count -gt 0 -or $KeepLogs) {
    Write-Host "Logs kept in: $WorkDir" -ForegroundColor Yellow
} else {
    Remove-Item -Recurse -Force $WorkDir -ErrorAction SilentlyContinue
}

if ($failed.Count -gt 0) {
    Write-Host "$($failed.Count) test case(s) FAILED." -ForegroundColor Red
    exit 1
}
Write-Host "All $($Results.Count) GPU/mpv matrix cases PASSED." -ForegroundColor Green
exit 0
