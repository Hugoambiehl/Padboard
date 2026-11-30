<#
.SYNOPSIS
  Step 0 of the Windows extended screen (docs/design/second-screen.md,
  section 7): can a standard (not elevated) process detach and attach
  Virtual Display Driver's monitor with SetDisplayConfig (CCD)?

.DESCRIPTION
  Windows test plan, section 25. Changes nothing but the display
  topology, and only VDD's monitor. Every line it prints also goes to
  vdd-ccd-probe.log next to where it runs.

    -Action List     paths, target names, positions (changes nothing)
    -Action Detach   VDD's monitor out of the desktop
    -Action Attach   VDD's monitor in, 1728x1080, right (or -Side Left)
                     of the other monitors, top-aligned
    -Action Cycle    Detach, Attach, Detach -Count times, timed

  -Save adds SDC_SAVE_TO_DATABASE (the topology Windows restores later);
  without it the change is meant to be temporary.
  -Match: what identifies VDD's target (friendly name or device path),
  default 'VDD by MTT|MttVDD'.

  Run it from a normal PowerShell window (not "as administrator"):
    powershell -ExecutionPolicy Bypass -File .\vdd-ccd-probe.ps1 -Action List
#>
[CmdletBinding()]
param(
    [ValidateSet('List', 'Detach', 'Attach', 'Cycle')]
    [string]$Action = 'List',
    [ValidateSet('Right', 'Left')]
    [string]$Side = 'Right',
    [switch]$Save,
    [int]$Count = 3,
    [string]$Match = 'VDD by MTT|MttVDD',
    [switch]$AllowElevated
)

$ErrorActionPreference = 'Stop'
$log = Join-Path (Get-Location) 'vdd-ccd-probe.log'

function Say([string]$text) {
    $line = '{0:HH:mm:ss.fff}  {1}' -f (Get-Date), $text
    Write-Output $line
    Add-Content -Path $log -Value $line -Encoding UTF8
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

public static class VddCcd
{
    [StructLayout(LayoutKind.Sequential)]
    public struct LUID { public uint LowPart; public int HighPart; }

    [StructLayout(LayoutKind.Sequential)]
    public struct RATIONAL { public uint Numerator; public uint Denominator; }

    [StructLayout(LayoutKind.Sequential)]
    public struct SOURCE_INFO { public LUID adapterId; public uint id; public uint modeInfoIdx; public uint statusFlags; }

    [StructLayout(LayoutKind.Sequential)]
    public struct TARGET_INFO
    {
        public LUID adapterId; public uint id; public uint modeInfoIdx;
        public uint outputTechnology; public uint rotation; public uint scaling;
        public RATIONAL refreshRate; public uint scanLineOrdering;
        public int targetAvailable; public uint statusFlags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct PATH_INFO { public SOURCE_INFO sourceInfo; public TARGET_INFO targetInfo; public uint flags; }

    [StructLayout(LayoutKind.Sequential)]
    public struct REGION { public uint cx; public uint cy; }

    [StructLayout(LayoutKind.Sequential)]
    public struct SIGNAL_INFO
    {
        public ulong pixelRate; public RATIONAL hSyncFreq; public RATIONAL vSyncFreq;
        public REGION activeSize; public REGION totalSize;
        public uint videoStandard; public uint scanLineOrdering;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct SOURCE_MODE { public uint width; public uint height; public uint pixelFormat; public int x; public int y; }

    [StructLayout(LayoutKind.Explicit)]
    public struct MODE_INFO
    {
        [FieldOffset(0)] public uint infoType;
        [FieldOffset(4)] public uint id;
        [FieldOffset(8)] public LUID adapterId;
        [FieldOffset(16)] public SIGNAL_INFO targetMode;
        [FieldOffset(16)] public SOURCE_MODE sourceMode;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct HEADER { public uint type; public uint size; public LUID adapterId; public uint id; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct TARGET_NAME
    {
        public HEADER header; public uint flags; public uint outputTechnology;
        public ushort edidManufactureId; public ushort edidProductCodeId; public uint connectorInstance;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string monitorFriendlyDeviceName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string monitorDevicePath;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct SOURCE_NAME
    {
        public HEADER header;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string viewGdiDeviceName;
    }

    [DllImport("user32.dll")]
    static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [DllImport("user32.dll")]
    static extern int QueryDisplayConfig(uint flags, ref uint numPaths, [Out] PATH_INFO[] paths,
        ref uint numModes, [Out] MODE_INFO[] modes, IntPtr topology);
    [DllImport("user32.dll")]
    static extern int SetDisplayConfig(uint numPaths, [In] PATH_INFO[] paths, uint numModes,
        [In] MODE_INFO[] modes, uint flags);
    [DllImport("user32.dll")]
    static extern int DisplayConfigGetDeviceInfo(ref TARGET_NAME name);
    [DllImport("user32.dll")]
    static extern int DisplayConfigGetDeviceInfo(ref SOURCE_NAME name);

    const uint QDC_ALL_PATHS = 1, QDC_ONLY_ACTIVE_PATHS = 2;
    const uint SDC_USE_SUPPLIED = 0x20, SDC_VALIDATE = 0x40, SDC_APPLY = 0x80;
    const uint SDC_SAVE_TO_DATABASE = 0x200, SDC_ALLOW_CHANGES = 0x400;
    const uint PATH_ACTIVE = 1, IDX_INVALID = 0xFFFFFFFF;
    const uint MODE_SOURCE = 1, MODE_TARGET = 2, PIXEL_32BPP = 4;
    public const uint WIDTH = 1728, HEIGHT = 1080;

    public static readonly List<string> Out = new List<string>();
    static void Say(string text) { Out.Add(text); }

    /// The struct sizes Windows expects (a wrong layout gives error 87).
    public static string Sizes()
    {
        return string.Format("sizes: path {0} (72), mode {1} (64), target name {2} (420), source name {3} (84)",
            Marshal.SizeOf(typeof(PATH_INFO)), Marshal.SizeOf(typeof(MODE_INFO)),
            Marshal.SizeOf(typeof(TARGET_NAME)), Marshal.SizeOf(typeof(SOURCE_NAME)));
    }

    public static string Error(int code)
    {
        switch (code)
        {
            case 0: return "0 (success)";
            case 5: return "5 (ERROR_ACCESS_DENIED)";
            case 31: return "31 (ERROR_GEN_FAILURE)";
            case 50: return "50 (ERROR_NOT_SUPPORTED)";
            case 87: return "87 (ERROR_INVALID_PARAMETER)";
            case 1610: return "1610 (ERROR_BAD_CONFIGURATION)";
            default: return code.ToString();
        }
    }

    static void Query(uint flags, out PATH_INFO[] paths, out MODE_INFO[] modes)
    {
        uint np, nm;
        int r = GetDisplayConfigBufferSizes(flags, out np, out nm);
        if (r != 0) throw new Exception("GetDisplayConfigBufferSizes: " + Error(r));
        paths = new PATH_INFO[np];
        modes = new MODE_INFO[nm];
        r = QueryDisplayConfig(flags, ref np, paths, ref nm, modes, IntPtr.Zero);
        if (r != 0) throw new Exception("QueryDisplayConfig: " + Error(r));
        Array.Resize(ref paths, (int)np);
        Array.Resize(ref modes, (int)nm);
    }

    public static TARGET_NAME TargetName(LUID adapter, uint id)
    {
        TARGET_NAME n = new TARGET_NAME();
        n.header.type = 2;
        n.header.size = (uint)Marshal.SizeOf(typeof(TARGET_NAME));
        n.header.adapterId = adapter;
        n.header.id = id;
        int r = DisplayConfigGetDeviceInfo(ref n);
        if (r != 0) { n.monitorFriendlyDeviceName = "(name: " + Error(r) + ")"; n.monitorDevicePath = ""; }
        return n;
    }

    public static string SourceName(LUID adapter, uint id)
    {
        SOURCE_NAME n = new SOURCE_NAME();
        n.header.type = 1;
        n.header.size = (uint)Marshal.SizeOf(typeof(SOURCE_NAME));
        n.header.adapterId = adapter;
        n.header.id = id;
        int r = DisplayConfigGetDeviceInfo(ref n);
        return r == 0 ? n.viewGdiDeviceName : "(source name: " + Error(r) + ")";
    }

    static bool Same(LUID a, LUID b) { return a.LowPart == b.LowPart && a.HighPart == b.HighPart; }

    static string Luid(LUID l) { return string.Format("{0:X}:{1:X}", l.HighPart, l.LowPart); }

    static bool IsVdd(PATH_INFO p, string match)
    {
        TARGET_NAME n = TargetName(p.targetInfo.adapterId, p.targetInfo.id);
        return Regex.IsMatch((n.monitorFriendlyDeviceName ?? "") + "|" + (n.monitorDevicePath ?? ""), match);
    }

    /// Every target once (QDC_ALL_PATHS repeats a target for each source
    /// it could show), then the active paths with their positions.
    public static void List(string match)
    {
        PATH_INFO[] all; MODE_INFO[] allModes;
        Query(QDC_ALL_PATHS, out all, out allModes);
        Say(string.Format("all paths: {0}", all.Length));
        Dictionary<string, bool> seen = new Dictionary<string, bool>();
        foreach (PATH_INFO p in all)
        {
            string key = Luid(p.targetInfo.adapterId) + "/" + p.targetInfo.id;
            if (seen.ContainsKey(key)) continue;
            seen[key] = true;
            TARGET_NAME n = TargetName(p.targetInfo.adapterId, p.targetInfo.id);
            Say(string.Format("target {0} available={1} tech={2} name='{3}' path='{4}'{5}",
                key, p.targetInfo.targetAvailable, p.targetInfo.outputTechnology,
                n.monitorFriendlyDeviceName, n.monitorDevicePath,
                IsVdd(p, match) ? "   <== VDD" : ""));
        }
        PATH_INFO[] active; MODE_INFO[] modes;
        Query(QDC_ONLY_ACTIVE_PATHS, out active, out modes);
        Say(string.Format("active paths: {0}", active.Length));
        foreach (PATH_INFO p in active)
        {
            TARGET_NAME n = TargetName(p.targetInfo.adapterId, p.targetInfo.id);
            string where = "(no source mode)";
            if (p.sourceInfo.modeInfoIdx != IDX_INVALID && p.sourceInfo.modeInfoIdx < modes.Length)
            {
                SOURCE_MODE m = modes[p.sourceInfo.modeInfoIdx].sourceMode;
                where = string.Format("{0}x{1} at ({2},{3})", m.width, m.height, m.x, m.y);
            }
            double hz = p.targetInfo.refreshRate.Denominator == 0 ? 0
                : (double)p.targetInfo.refreshRate.Numerator / p.targetInfo.refreshRate.Denominator;
            Say(string.Format("  {0} '{1}' {2} {3:F2} Hz source {4}/{5}{6}",
                SourceName(p.sourceInfo.adapterId, p.sourceInfo.id), n.monitorFriendlyDeviceName,
                where, hz, Luid(p.sourceInfo.adapterId), p.sourceInfo.id,
                IsVdd(p, match) ? "   <== VDD" : ""));
        }
    }

    static int Apply(PATH_INFO[] paths, MODE_INFO[] modes, bool save, string what)
    {
        uint flags = SDC_USE_SUPPLIED | SDC_ALLOW_CHANGES;
        int check = SetDisplayConfig((uint)paths.Length, paths, (uint)modes.Length, modes, flags | SDC_VALIDATE);
        Say(what + ": validate " + Error(check));
        if (save) flags |= SDC_SAVE_TO_DATABASE;
        System.Diagnostics.Stopwatch watch = System.Diagnostics.Stopwatch.StartNew();
        int r = SetDisplayConfig((uint)paths.Length, paths, (uint)modes.Length, modes, flags | SDC_APPLY);
        watch.Stop();
        Say(string.Format("{0}: apply{1} {2} in {3} ms", what, save ? " +save" : "", Error(r),
            watch.ElapsedMilliseconds));
        return r;
    }

    /// The active paths, VDD's marked inactive (the others unchanged).
    public static int Detach(string match, bool save)
    {
        PATH_INFO[] active; MODE_INFO[] modes;
        Query(QDC_ONLY_ACTIVE_PATHS, out active, out modes);
        int vdd = 0;
        for (int i = 0; i < active.Length; i++)
        {
            if (!IsVdd(active[i], match)) continue;
            active[i].flags &= ~PATH_ACTIVE;
            vdd++;
        }
        if (vdd == 0) { Say("detach: VDD is not attached, nothing to do"); return 0; }
        if (vdd == active.Length) { Say("detach: VDD is the only active monitor, refused"); return -1; }
        return Apply(active, modes, save, "detach");
    }

    /// The active paths plus VDD's on a free source of its adapter, with a
    /// source mode of 1728x1080 against the other monitors.
    public static int Attach(string match, bool left, bool save)
    {
        PATH_INFO[] active; MODE_INFO[] modes;
        Query(QDC_ONLY_ACTIVE_PATHS, out active, out modes);
        foreach (PATH_INFO p in active)
            if (IsVdd(p, match)) { Say("attach: VDD is already attached, nothing to do"); return 0; }
        PATH_INFO[] all; MODE_INFO[] allModes;
        Query(QDC_ALL_PATHS, out all, out allModes);
        int found = -1;
        for (int i = 0; i < all.Length && found < 0; i++)
        {
            PATH_INFO p = all[i];
            if (!IsVdd(p, match) || p.targetInfo.targetAvailable == 0) continue;
            bool used = false;
            foreach (PATH_INFO a in active)
                if (Same(a.sourceInfo.adapterId, p.sourceInfo.adapterId) && a.sourceInfo.id == p.sourceInfo.id) used = true;
            if (!used) found = i;
        }
        if (found < 0)
        {
            Say("attach: no available VDD path with a free source (is the driver installed?)");
            return -1;
        }
        // Against the outermost monitor, top-aligned with the main one (at 0,0).
        int minX = 0, maxX = 0, top = 0;
        bool first = true;
        foreach (PATH_INFO a in active)
        {
            if (a.sourceInfo.modeInfoIdx == IDX_INVALID || a.sourceInfo.modeInfoIdx >= modes.Length) continue;
            SOURCE_MODE m = modes[a.sourceInfo.modeInfoIdx].sourceMode;
            if (first || m.x < minX) minX = m.x;
            if (first || m.x + (int)m.width > maxX) maxX = m.x + (int)m.width;
            first = false;
        }
        PATH_INFO path = all[found];
        path.flags = PATH_ACTIVE;
        path.targetInfo.modeInfoIdx = IDX_INVALID;
        MODE_INFO mode = new MODE_INFO();
        mode.infoType = MODE_SOURCE;
        mode.id = path.sourceInfo.id;
        mode.adapterId = path.sourceInfo.adapterId;
        mode.sourceMode.width = WIDTH;
        mode.sourceMode.height = HEIGHT;
        mode.sourceMode.pixelFormat = PIXEL_32BPP;
        mode.sourceMode.x = left ? minX - (int)WIDTH : maxX;
        mode.sourceMode.y = top;
        List<MODE_INFO> newModes = new List<MODE_INFO>(modes);
        path.sourceInfo.modeInfoIdx = (uint)newModes.Count;
        newModes.Add(mode);
        List<PATH_INFO> paths = new List<PATH_INFO>(active);
        paths.Add(path);
        Say(string.Format("attach: target {0}/{1} on source {2}, {3}x{4} at ({5},{6})",
            Luid(path.targetInfo.adapterId), path.targetInfo.id, path.sourceInfo.id,
            WIDTH, HEIGHT, mode.sourceMode.x, mode.sourceMode.y));
        return Apply(paths.ToArray(), newModes.ToArray(), save, "attach");
    }
}
'@

function Flush {
    foreach ($line in [VddCcd]::Out) { Say $line }
    [VddCcd]::Out.Clear()
}

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$elevated = (New-Object Security.Principal.WindowsPrincipal $identity).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
Say ('--- vdd-ccd-probe {0} side={1} save={2} elevated={3} user={4}' -f `
    $Action, $Side, [bool]$Save, $elevated, $env:USERNAME)
Say ('Windows {0} (build {1})' -f `
    (Get-CimInstance Win32_OperatingSystem).Caption, [Environment]::OSVersion.Version.Build)
Say ([VddCcd]::Sizes())
if ($elevated -and -not $AllowElevated) {
    Say 'STOP: this PowerShell runs as administrator; the point is to prove it works without. Open a normal one.'
    exit 2
}

function Show-State {
    [VddCcd]::List($Match); Flush
    Add-Type -AssemblyName System.Windows.Forms
    foreach ($s in [System.Windows.Forms.Screen]::AllScreens) {
        Say ('  screen {0} {1} primary={2}' -f $s.DeviceName, $s.Bounds, $s.Primary)
    }
}

$result = 0
switch ($Action) {
    'List' { Show-State }
    'Detach' {
        $result = [VddCcd]::Detach($Match, [bool]$Save); Flush
        Start-Sleep -Milliseconds 500; Show-State
    }
    'Attach' {
        $result = [VddCcd]::Attach($Match, $Side -eq 'Left', [bool]$Save); Flush
        Start-Sleep -Milliseconds 500; Show-State
    }
    'Cycle' {
        Show-State
        for ($i = 1; $i -le $Count; $i++) {
            Say "cycle $i / $Count"
            $result = [VddCcd]::Detach($Match, [bool]$Save); Flush
            Start-Sleep -Seconds 2
            $result = [VddCcd]::Attach($Match, $Side -eq 'Left', [bool]$Save); Flush
            Start-Sleep -Seconds 2
        }
        $result = [VddCcd]::Detach($Match, [bool]$Save); Flush
        Start-Sleep -Milliseconds 500; Show-State
    }
}
Say "--- done, result $result (log: $log)"
exit ([int]($result -ne 0))
