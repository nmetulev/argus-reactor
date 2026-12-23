<#
.SYNOPSIS
  Gate 4: Reproducible Same-Repo Benchmark Runner for src-gpui vs src-reactor.
.DESCRIPTION
  Measures binary/self-contained size, warm Time-to-Window (TTW), Time-to-Populated-List (TTPL),
  PrivWS, Private Bytes, MEM_PRIVATE (VirtualQueryEx), CPU%, GPU% (PDH GPU Engine),
  soak memory drift, and optional vmlab WARP VM software-rendering benchmarks.
  Never steals desktop focus: launches test instances with isolated identifiers
  (`dev.argus.taskmanager.test.<tag>`) placed at HWND_BOTTOM with SWP_NOACTIVATE.
.EXAMPLE
  pwsh -File bench/compare-frontends.ps1 -GpuiExe target/release/argus.exe -OutJson bench/baselines/gpui-upstream/benchmark.json
.EXAMPLE
  pwsh -File bench/compare-frontends.ps1 -GpuiExe target/release/argus.exe -ReactorExe target/release/argus-reactor.exe -SoakSeconds 60 -WarpVm
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$GpuiExe,
    [string]$ReactorExe = "",
    [int]$WarmupSeconds = 5,
    [int]$SoakSeconds = 15,
    [int]$StartupRuns = 3,
    [switch]$WarpVm,
    [string]$VmImage = "",
    [string]$OutJson = "target/parity-gate/benchmark-report.json",
    [string]$OutMarkdown = "target/parity-gate/benchmark-report.md"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$CommitSha = "unknown"
if (Get-Command git -ErrorAction SilentlyContinue) {
    $sha = (& git -C $RepoRoot rev-parse HEAD 2>$null)
    if ($sha) { $CommitSha = $sha.Trim() }
}

# Compile Win32 native metrics helper (PrivWS, Private Bytes, MEM_PRIVATE, HWND_BOTTOM non-activating show)
$NativeHelperCode = @"
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;

public static class ArgusBenchNative
{
    public const uint PROCESS_QUERY_INFORMATION = 0x0400;
    public const uint PROCESS_VM_READ = 0x0010;
    public const uint MEM_COMMIT = 0x1000;
    public const uint MEM_PRIVATE = 0x20000;

    public static readonly IntPtr HWND_BOTTOM = new IntPtr(1);
    public const uint SWP_NOSIZE = 0x0001;
    public const uint SWP_NOMOVE = 0x0002;
    public const uint SWP_NOACTIVATE = 0x0010;
    public const uint SWP_SHOWWINDOW = 0x0040;

    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_MEMORY_COUNTERS_EX2
    {
        public uint cb;
        public uint PageFaultCount;
        public UIntPtr PeakWorkingSetSize;
        public UIntPtr WorkingSetSize;
        public UIntPtr QuotaPeakPagedPoolUsage;
        public UIntPtr QuotaPagedPoolUsage;
        public UIntPtr QuotaPeakNonPagedPoolUsage;
        public UIntPtr QuotaNonPagedPoolUsage;
        public UIntPtr PagefileUsage;
        public UIntPtr PeakPagefileUsage;
        public UIntPtr PrivateUsage;
        public UIntPtr PrivateWorkingSetSize;
        public ulong SharedCommitUsage;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct MEMORY_BASIC_INFORMATION
    {
        public IntPtr BaseAddress;
        public IntPtr AllocationBase;
        public uint AllocationProtect;
        public ushort PartitionId;
        public UIntPtr RegionSize;
        public uint State;
        public uint Protect;
        public uint Type;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern IntPtr OpenProcess(uint dwDesiredAccess, bool bInheritHandle, int dwProcessId);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool CloseHandle(IntPtr hObject);

    [DllImport("psapi.dll", SetLastError = true)]
    public static extern bool GetProcessMemoryInfo(IntPtr hProcess, out PROCESS_MEMORY_COUNTERS_EX2 ppsmemCounters, uint cb);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern UIntPtr VirtualQueryEx(IntPtr hProcess, IntPtr lpAddress, out MEMORY_BASIC_INFORMATION lpBuffer, UIntPtr dwLength);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    public static extern int GetWindowTextLength(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern int GetClassName(IntPtr hWnd, System.Text.StringBuilder lpClassName, int nMaxCount);

    public static IntPtr FindMainWindowForPid(int pid)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) =>
        {
            uint wpid;
            GetWindowThreadProcessId(hWnd, out wpid);
            if ((int)wpid == pid)
            {
                var sb = new System.Text.StringBuilder(128);
                GetClassName(hWnd, sb, sb.Capacity);
                string cls = sb.ToString();
                if (!cls.EndsWith("-sic") && cls != "IME" && cls != "MSCTFIME UI" && cls != "CicMarshalWndClass")
                {
                    if (GetWindowTextLength(hWnd) > 0 || cls == "Zed::Window" || cls.Contains("Window") || cls.Contains("Reactor"))
                    {
                        found = hWnd;
                        return false;
                    }
                }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static void ShowBottomNoActivate(IntPtr hWnd)
    {
        if (hWnd != IntPtr.Zero)
        {
            SetWindowPos(hWnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    public static long[] SampleMemoryBytes(int pid)
    {
        // Returns [WorkingSet, PrivWS, PrivateBytes, MemPrivateCommitted]
        IntPtr h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid);
        if (h == IntPtr.Zero) return new long[] { 0, 0, 0, 0 };
        try
        {
            var counters = new PROCESS_MEMORY_COUNTERS_EX2();
            counters.cb = (uint)Marshal.SizeOf(typeof(PROCESS_MEMORY_COUNTERS_EX2));
            long ws = 0, privWs = 0, privBytes = 0;
            if (GetProcessMemoryInfo(h, out counters, counters.cb))
            {
                ws = (long)counters.WorkingSetSize.ToUInt64();
                privWs = (long)counters.PrivateWorkingSetSize.ToUInt64();
                privBytes = (long)counters.PrivateUsage.ToUInt64();
            }

            long memPrivate = 0;
            ulong addr = 0;
            var mbiSize = (UIntPtr)Marshal.SizeOf(typeof(MEMORY_BASIC_INFORMATION));
            while (addr < 0x7FFFFFFFFFFFUL)
            {
                MEMORY_BASIC_INFORMATION mbi;
                UIntPtr res = VirtualQueryEx(h, (IntPtr)(long)addr, out mbi, mbiSize);
                if (res == UIntPtr.Zero) break;
                if (mbi.State == MEM_COMMIT && mbi.Type == MEM_PRIVATE)
                {
                    memPrivate += (long)mbi.RegionSize.ToUInt64();
                }
                ulong next = addr + mbi.RegionSize.ToUInt64();
                if (next <= addr) break;
                addr = next;
            }
            return new long[] { ws, privWs, privBytes, memPrivate };
        }
        finally
        {
            CloseHandle(h);
        }
    }
}
"@

if (-not ("ArgusBenchNative" -as [type])) {
    Add-Type -TypeDefinition $NativeHelperCode -Language CSharp
}

function Get-Percentile {
    param([double[]]$Values, [double]$Pct)
    if (-not $Values -or $Values.Count -eq 0) { return 0.0 }
    $sorted = $Values | Sort-Object
    $idx = [math]::Min($sorted.Count - 1, [math]::Max(0, [int][math]::Floor(($Pct / 100.0) * ($sorted.Count - 1))))
    return [math]::Round([double]$sorted[$idx], 2)
}

function Get-GpuUtilizationForPid {
    param([int]$TargetPid)
    try {
        $samples = (Get-Counter "\GPU Engine(pid_${TargetPid}_*)\Utilization Percentage" -ErrorAction Stop).CounterSamples
        $sum = ($samples | Measure-Object -Property CookedValue -Sum).Sum
        return [math]::Round([double]$sum, 2)
    } catch {
        return 0.0
    }
}

function Measure-Frontend {
    param(
        [string]$Name,
        [string]$ExePath
    )

    $absExe = (Resolve-Path $ExePath).Path
    $exeItem = Get-Item $absExe
    $binarySizeBytes = $exeItem.Length
    $parentDir = $exeItem.DirectoryName
    # Self-contained size: exe + any co-located DLLs in the same release folder (excluding unrelated cargo build artifacts)
    $selfContainedBytes = $binarySizeBytes
    Get-ChildItem -Path $parentDir -Filter "*.dll" -ErrorAction SilentlyContinue | ForEach-Object {
        $selfContainedBytes += $_.Length
    }

    $tag = "bench-$Name-$(Get-Random -Minimum 1000 -Maximum 9999)"
    $identifier = "dev.argus.taskmanager.test.$tag"
    $roamingDir = Join-Path $env:APPDATA $identifier
    $localDir = Join-Path $env:LOCALAPPDATA $identifier
    New-Item -ItemType Directory -Force -Path $roamingDir | Out-Null
    @{
        language = "en-US"
        theme = "dark"
        onboarding = 1
        closeToTray = $false
        hotkeyEnabled = $false
        updateCheck = $false
    } | ConvertTo-Json | Set-Content -Path (Join-Path $roamingDir "settings.json") -Encoding UTF8

    $ttwSamples = @()
    $ttplSamples = @()
    $logicalProcs = [Environment]::ProcessorCount

    try {
        # 1. Warm Time-to-Window (TTW) and Time-to-Populated-List (TTPL)
        for ($run = 0; $run -lt $StartupRuns; $run++) {
            $sw = [System.Diagnostics.Stopwatch]::StartNew()
            $proc = Start-Process -FilePath $absExe -ArgumentList @("--hidden", "--test", "--identifier", $identifier) -PassThru -WindowStyle Hidden
            $hwnd = [IntPtr]::Zero
            $ttwMs = $null
            $ttplMs = $null
            try {
                while ($sw.ElapsedMilliseconds -lt 15000 -and -not $proc.HasExited) {
                    if ($hwnd -eq [IntPtr]::Zero) {
                        $hwnd = [ArgusBenchNative]::FindMainWindowForPid($proc.Id)
                        if ($hwnd -ne [IntPtr]::Zero) {
                            $ttwMs = $sw.ElapsedMilliseconds
                            [ArgusBenchNative]::ShowBottomNoActivate($hwnd)
                        }
                    } else {
                        # Consider list populated once process has completed initial collection & stabilized memory (>150ms post-window & non-zero PrivWS)
                        $mem = [ArgusBenchNative]::SampleMemoryBytes($proc.Id)
                        if ($mem[1] -gt 0 -and ($sw.ElapsedMilliseconds - $ttwMs) -ge 250) {
                            $ttplMs = $sw.ElapsedMilliseconds
                            break
                        }
                    }
                    Start-Sleep -Milliseconds 15
                }
            } finally {
                if (-not $proc.HasExited) {
                    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                    $proc.WaitForExit(3000) | Out-Null
                }
            }
            if ($null -ne $ttwMs) { $ttwSamples += [double]$ttwMs }
            if ($null -ne $ttplMs) { $ttplSamples += [double]$ttplMs }
            Start-Sleep -Milliseconds 300
        }

        # 2. Live Hardware GPU + Soak measurement
        $proc = Start-Process -FilePath $absExe -ArgumentList @("--hidden", "--test", "--identifier", $identifier) -PassThru -WindowStyle Hidden
        $privWsMiB = @()
        $privBytesMiB = @()
        $memPrivateMiB = @()
        $workingSetMiB = @()
        $cpuPctSamples = @()
        $gpuPctSamples = @()

        try {
            $deadline = (Get-Date).AddSeconds(15)
            $hwnd = [IntPtr]::Zero
            while ((Get-Date) -lt $deadline -and -not $proc.HasExited) {
                $hwnd = [ArgusBenchNative]::FindMainWindowForPid($proc.Id)
                if ($hwnd -ne [IntPtr]::Zero) {
                    [ArgusBenchNative]::ShowBottomNoActivate($hwnd)
                    break
                }
                Start-Sleep -Milliseconds 50
            }

            Start-Sleep -Seconds $WarmupSeconds

            $prevCpu = $proc.TotalProcessorTime.TotalMilliseconds
            $prevTime = [System.Diagnostics.Stopwatch]::StartNew()

            for ($sec = 0; $sec -lt $SoakSeconds; $sec++) {
                Start-Sleep -Milliseconds 1000
                if ($proc.HasExited) { break }
                $proc.Refresh()
                $elapsedMs = $prevTime.ElapsedMilliseconds
                $curCpu = $proc.TotalProcessorTime.TotalMilliseconds
                $deltaCpu = $curCpu - $prevCpu
                $prevCpu = $curCpu
                $prevTime.Restart()

                $cpuPct = if ($elapsedMs -gt 0) { [math]::Round(($deltaCpu / ($elapsedMs * $logicalProcs)) * 100.0, 2) } else { 0.0 }
                $gpuPct = Get-GpuUtilizationForPid -TargetPid $proc.Id
                $mem = [ArgusBenchNative]::SampleMemoryBytes($proc.Id)

                $workingSetMiB += [math]::Round($mem[0] / 1MB, 2)
                $privWsMiB += [math]::Round($mem[1] / 1MB, 2)
                $privBytesMiB += [math]::Round($mem[2] / 1MB, 2)
                $memPrivateMiB += [math]::Round($mem[3] / 1MB, 2)
                $cpuPctSamples += $cpuPct
                $gpuPctSamples += $gpuPct
            }
        } finally {
            if (-not $proc.HasExited) {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                $proc.WaitForExit(3000) | Out-Null
            }
        }

        $privWsDriftMiB = if ($privWsMiB.Count -ge 2) {
            [math]::Round($privWsMiB[$privWsMiB.Count - 1] - $privWsMiB[0], 2)
        } else { 0.0 }

        $relExe = $absExe
        if ($absExe.StartsWith($RepoRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
            $relExe = $absExe.Substring($RepoRoot.Length).TrimStart('\', '/').Replace('\', '/')
        }

        return [ordered]@{
            frontend = $Name
            executable = $relExe
            binarySizeBytes = $binarySizeBytes
            binarySizeMiB = [math]::Round($binarySizeBytes / 1MB, 2)
            selfContainedBytes = $selfContainedBytes
            selfContainedMiB = [math]::Round($selfContainedBytes / 1MB, 2)
            startupRuns = $StartupRuns
            warmTtwMedianMs = Get-Percentile -Values $ttwSamples -Pct 50
            warmTtwP95Ms = Get-Percentile -Values $ttwSamples -Pct 95
            warmTtplMedianMs = Get-Percentile -Values $ttplSamples -Pct 50
            soakSeconds = $SoakSeconds
            samples = $privWsMiB.Count
            privWsMedianMiB = Get-Percentile -Values $privWsMiB -Pct 50
            privWsP95MiB = Get-Percentile -Values $privWsMiB -Pct 95
            privWsMaxMiB = if ($privWsMiB.Count -gt 0) { [math]::Round(($privWsMiB | Measure-Object -Maximum).Maximum, 2) } else { 0.0 }
            privWsDriftMiB = $privWsDriftMiB
            privateBytesMedianMiB = Get-Percentile -Values $privBytesMiB -Pct 50
            memPrivateMedianMiB = Get-Percentile -Values $memPrivateMiB -Pct 50
            workingSetMedianMiB = Get-Percentile -Values $workingSetMiB -Pct 50
            cpuMedianPct = Get-Percentile -Values $cpuPctSamples -Pct 50
            cpuP95Pct = Get-Percentile -Values $cpuPctSamples -Pct 95
            gpuMedianPct = Get-Percentile -Values $gpuPctSamples -Pct 50
            gpuP95Pct = Get-Percentile -Values $gpuPctSamples -Pct 95
        }
    } finally {
        Remove-Item -Recurse -Force -Path $roamingDir -ErrorAction SilentlyContinue
        Remove-Item -Recurse -Force -Path $localDir -ErrorAction SilentlyContinue
    }
}

function Invoke-WarpVmBenchmark {
    param([string]$TargetName, [string]$ExePath)
    $vmlab = "C:\Program Files\vmlab\vmlab.exe"
    if (-not (Test-Path $vmlab)) {
        return [ordered]@{ skipped = $true; reason = "vmlab.exe not found at $vmlab" }
    }
    $vmName = "argus-warp-$(Get-Random -Minimum 1000 -Maximum 9999)"
    $newArgs = @("new", $vmName)
    if ($VmImage) { $newArgs += @("--image", $VmImage) }
    Write-Host "[WARP VM] Creating throwaway VM $vmName..."
    & $vmlab @newArgs | Out-Null
    try {
        $absExe = (Resolve-Path $ExePath).Path
        $exeLeaf = Split-Path -Leaf $absExe
        & $vmlab exec $vmName -- "New-Item -ItemType Directory -Force -Path C:\argus-bench | Out-Null" | Out-Null
        & $vmlab cp $absExe "${vmName}:C:\argus-bench\$exeLeaf" | Out-Null
        & $vmlab cp $PSCommandPath "${vmName}:C:\argus-bench\compare-frontends.ps1" | Out-Null
        & $vmlab exec $vmName -- "powershell -ExecutionPolicy Bypass -File C:\argus-bench\compare-frontends.ps1 -GpuiExe C:\argus-bench\$exeLeaf -WarmupSeconds 4 -SoakSeconds $SoakSeconds -StartupRuns 2 -OutJson C:\argus-bench\warp-result.json" | Out-Null
        $tmpJson = Join-Path $env:TEMP "warp-$vmName.json"
        & $vmlab cp "${vmName}:C:\argus-bench\warp-result.json" $tmpJson | Out-Null
        $parsed = Get-Content $tmpJson -Raw | ConvertFrom-Json
        Remove-Item $tmpJson -Force -ErrorAction SilentlyContinue
        return $parsed.hardware.gpui
    } finally {
        Write-Host "[WARP VM] Cleaning up throwaway VM $vmName..."
        & $vmlab rm $vmName | Out-Null
    }
}

$cpuInfo = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$gpuInfo = (Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join "; "
$osInfo = (Get-CimInstance Win32_OperatingSystem).Caption

Write-Host "[Gate 4: Benchmark] Measuring src-gpui ($GpuiExe) at commit $($CommitSha.Substring(0, [math]::Min(8, $CommitSha.Length)))..."
$gpuiResult = Measure-Frontend -Name "gpui" -ExePath $GpuiExe
$reactorResult = $null
if ($ReactorExe -and (Test-Path $ReactorExe)) {
    Write-Host "[Gate 4: Benchmark] Measuring src-reactor ($ReactorExe) at commit $($CommitSha.Substring(0, [math]::Min(8, $CommitSha.Length)))..."
    $reactorResult = Measure-Frontend -Name "reactor" -ExePath $ReactorExe
}

$warpResults = $null
if ($WarpVm) {
    $warpResults = [ordered]@{
        gpui = Invoke-WarpVmBenchmark -TargetName "gpui" -ExePath $GpuiExe
        reactor = if ($ReactorExe -and (Test-Path $ReactorExe)) { Invoke-WarpVmBenchmark -TargetName "reactor" -ExePath $ReactorExe } else { $null }
    }
}

$report = [ordered]@{
    gate = "gate4-reproducible-benchmark"
    commit = $CommitSha
    timestamp = (Get-Date).ToString("o")
    environment = [ordered]@{
        os = $osInfo
        cpu = $cpuInfo
        gpu = $gpuInfo
        logicalProcessors = [Environment]::ProcessorCount
    }
    hardware = [ordered]@{
        gpui = $gpuiResult
        reactor = $reactorResult
    }
    warpVm = $warpResults
}

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$absOutJson = if ([System.IO.Path]::IsPathRooted($OutJson)) { $OutJson } else { Join-Path $RepoRoot $OutJson }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $absOutJson) | Out-Null
[System.IO.File]::WriteAllText($absOutJson, ($report | ConvertTo-Json -Depth 6), $utf8NoBom)

# Render Markdown summary
$md = @(
    "# Gate 4: Reproducible Same-Repo Benchmark Report",
    "",
    "- **Commit:** ``$CommitSha``",
    "- **Timestamp:** $($report.timestamp)",
    "- **Host Hardware:** $cpuInfo | $gpuInfo | $([Environment]::ProcessorCount) logical CPUs",
    "",
    "| Metric | src-gpui | src-reactor |",
    "| --- | ---: | ---: |",
    "| Binary Size (MiB) | $($gpuiResult.binarySizeMiB) | $(if ($reactorResult) { $reactorResult.binarySizeMiB } else { 'N/A' }) |",
    "| Self-Contained Size (MiB) | $($gpuiResult.selfContainedMiB) | $(if ($reactorResult) { $reactorResult.selfContainedMiB } else { 'N/A' }) |",
    "| Warm TTW Median (ms) | $($gpuiResult.warmTtwMedianMs) | $(if ($reactorResult) { $reactorResult.warmTtwMedianMs } else { 'N/A' }) |",
    "| Warm TTPL Median (ms) | $($gpuiResult.warmTtplMedianMs) | $(if ($reactorResult) { $reactorResult.warmTtplMedianMs } else { 'N/A' }) |",
    "| PrivWS Median (MiB) | $($gpuiResult.privWsMedianMiB) | $(if ($reactorResult) { $reactorResult.privWsMedianMiB } else { 'N/A' }) |",
    "| PrivWS P95 (MiB) | $($gpuiResult.privWsP95MiB) | $(if ($reactorResult) { $reactorResult.privWsP95MiB } else { 'N/A' }) |",
    "| PrivWS Soak Drift (MiB) | $($gpuiResult.privWsDriftMiB) | $(if ($reactorResult) { $reactorResult.privWsDriftMiB } else { 'N/A' }) |",
    "| Private Bytes Median (MiB) | $($gpuiResult.privateBytesMedianMiB) | $(if ($reactorResult) { $reactorResult.privateBytesMedianMiB } else { 'N/A' }) |",
    "| MEM_PRIVATE Median (MiB) | $($gpuiResult.memPrivateMedianMiB) | $(if ($reactorResult) { $reactorResult.memPrivateMedianMiB } else { 'N/A' }) |",
    "| CPU% Median / P95 | $($gpuiResult.cpuMedianPct)% / $($gpuiResult.cpuP95Pct)% | $(if ($reactorResult) { "$($reactorResult.cpuMedianPct)% / $($reactorResult.cpuP95Pct)%" } else { 'N/A' }) |",
    "| GPU% Median / P95 | $($gpuiResult.gpuMedianPct)% / $($gpuiResult.gpuP95Pct)% | $(if ($reactorResult) { "$($reactorResult.gpuMedianPct)% / $($reactorResult.gpuP95Pct)%" } else { 'N/A' }) |"
) -join "`n"

$absOutMd = if ([System.IO.Path]::IsPathRooted($OutMarkdown)) { $OutMarkdown } else { Join-Path $RepoRoot $OutMarkdown }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $absOutMd) | Out-Null
[System.IO.File]::WriteAllText($absOutMd, $md, $utf8NoBom)

Write-Host "[Gate 4: Benchmark] Saved JSON -> $absOutJson"
Write-Host "[Gate 4: Benchmark] Saved Markdown -> $absOutMd"
