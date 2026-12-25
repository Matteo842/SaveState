<#
.SYNOPSIS
  Measures the time from launch to the first visible window of a program (warm start).

.DESCRIPTION
  Starts the program, polls until one of its processes owns a visible top-level window
  whose title matches -WindowTitle, prints the milliseconds, waits for the program to
  exit, repeats. The same method is used for the Tauri prototype and for SaveState 3.x,
  so the numbers are comparable. Precision is about 10-20 ms (polling).

  -WindowTitle matters: Tauri's single-instance plugin owns an invisible-but-"visible"
  helper window (title ending in "-siw") that would otherwise be detected first.

.EXAMPLE
  # Prototype: it closes itself 1.5 s after showing its windows.
  .\measure-startup.ps1 -Exe .\src-tauri\target\release\dnd-tauri.exe -Arguments "--exit-when-ready" -WindowTitle "A *"

.EXAMPLE
  # SaveState 3.x: close it yourself after each run (also from the tray), then press Enter.
  .\measure-startup.ps1 -Exe "C:\path\to\SaveState.exe" -WindowTitle "SaveState*" -Runs 3 -Manual

.EXAMPLE
  # Sandbox copy only: after each run, force-close the processes whose exe lives under -KillUnder.
  .\measure-startup.ps1 -Exe "D:\sandbox\app\SaveState.exe" -WindowTitle "SaveState*" -KillUnder "D:\sandbox"
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$WindowTitle,
    [int]$Runs = 5,
    [string]$Arguments = "",
    [switch]$Manual,
    # Never point this at a real installation: processes are killed without saving.
    [string]$KillUnder = ""
)

$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
$name = [IO.Path]::GetFileNameWithoutExtension($Exe)

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class WindowProbe {
    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);

    // Titles of the visible top-level windows owned by the given process ids.
    public static List<string> VisibleTitles(HashSet<uint> pids) {
        var titles = new List<string>();
        EnumWindows((hwnd, _) => {
            uint pid;
            GetWindowThreadProcessId(hwnd, out pid);
            if (pids.Contains(pid) && IsWindowVisible(hwnd)) {
                var text = new StringBuilder(256);
                GetWindowText(hwnd, text, 256);
                titles.Add(text.ToString());
            }
            return true;
        }, IntPtr.Zero);
        return titles;
    }
}
"@

$times = @()

for ($run = 1; $run -le $Runs; $run++) {
    if (Get-Process -Name $name -ErrorAction SilentlyContinue) {
        Write-Host "$name is already running: close it first (also from the tray)."
        exit 1
    }

    $clock = [Diagnostics.Stopwatch]::StartNew()
    if ($Arguments) {
        Start-Process -FilePath $Exe -ArgumentList $Arguments | Out-Null
    } else {
        Start-Process -FilePath $Exe | Out-Null
    }

    $ms = $null
    while ($clock.ElapsedMilliseconds -lt 30000) {
        $pids = New-Object 'System.Collections.Generic.HashSet[uint32]'
        foreach ($p in @(Get-Process -Name $name -ErrorAction SilentlyContinue)) {
            [void]$pids.Add([uint32]$p.Id)
        }
        if ($pids.Count -gt 0) {
            $match = [WindowProbe]::VisibleTitles($pids) | Where-Object { $_ -like $WindowTitle } | Select-Object -First 1
            if ($match) {
                $ms = $clock.ElapsedMilliseconds
                break
            }
        }
        Start-Sleep -Milliseconds 10
    }

    if ($null -eq $ms) {
        Write-Host "run ${run}: no visible window titled '$WindowTitle' within 30 s"
    } else {
        Write-Host "run ${run}: $ms ms ('$match')"
        $times += $ms
    }

    if ($Manual) {
        Read-Host "Close $name (also from the tray), then press Enter" | Out-Null
    } elseif ($KillUnder) {
        Start-Sleep -Milliseconds 1500
        $root = (Resolve-Path $KillUnder).Path
        Get-Process -Name $name -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -and $_.Path.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) } |
            Stop-Process -Force
    }
    $wait = [Diagnostics.Stopwatch]::StartNew()
    while ((Get-Process -Name $name -ErrorAction SilentlyContinue) -and $wait.ElapsedMilliseconds -lt 60000) {
        Start-Sleep -Milliseconds 200
    }
    # Let the OS settle before the next run.
    Start-Sleep -Seconds 1
}

if ($times.Count -gt 0) {
    $sorted = $times | Sort-Object
    $median = $sorted[[int][Math]::Floor(($sorted.Count - 1) / 2)]
    Write-Host ("median: {0} ms   min: {1} ms   max: {2} ms   runs: {3}" -f $median, $sorted[0], $sorted[-1], $times.Count)
}
