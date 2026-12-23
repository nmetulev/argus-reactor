<#
.SYNOPSIS
  Live Windows UI Automation (UIA) tree inspector for an owned test window PID.
.DESCRIPTION
  Walks the live UIA tree of the target process's main HWND without stealing focus
  or sending any mouse/keyboard input. Outputs structured JSON to stdout.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [int]$TargetPid,
    [int]$MaxDepth = 10,
    [int]$MaxNodes = 1500
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName PresentationFramework

$root = [System.Windows.Automation.AutomationElement]::RootElement
$pidCond = New-Object System.Windows.Automation.PropertyCondition(
    [System.Windows.Automation.AutomationElement]::ProcessIdProperty,
    $TargetPid
)

$windows = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $pidCond)
$mainWin = $null
for ($i = 0; $i -lt $windows.Count; $i++) {
    $cand = $windows.Item($i)
    $cls = $cand.Current.ClassName
    if ($cls -and -not $cls.EndsWith("-sic") -and $cls -ne "IME" -and $cls -ne "MSCTFIME UI") {
        $mainWin = $cand
        break
    }
}

if ($null -eq $mainWin) {
    @{
        found = $false
        pid = $TargetPid
        error = "No top-level UIA window found for PID $TargetPid"
    } | ConvertTo-Json -Depth 4
    exit 2
}

$interactiveTypes = @(
    "ControlType.Button",
    "ControlType.TabItem",
    "ControlType.DataItem",
    "ControlType.ListItem",
    "ControlType.Edit",
    "ControlType.CheckBox",
    "ControlType.ComboBox",
    "ControlType.MenuItem",
    "ControlType.TreeItem",
    "ControlType.RadioButton",
    "ControlType.Slider",
    "ControlType.Hyperlink"
)

$walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
$controlCounts = @{}
$patternsSet = New-Object System.Collections.Generic.HashSet[string]
$sampleInteractive = New-Object System.Collections.ArrayList
$unnamedInteractive = New-Object System.Collections.ArrayList
$script:totalNodes = 0
$script:namedNodes = 0
$script:keyboardFocusableNodes = 0
$script:maxDepthSeen = 0

function Walk-UiaNode {
    param($El, [int]$Depth)
    if ($null -eq $El -or $script:totalNodes -ge $MaxNodes -or $Depth -gt $MaxDepth) { return }
    $script:totalNodes++
    if ($Depth -gt $script:maxDepthSeen) { $script:maxDepthSeen = $Depth }

    try {
        $cur = $El.Current
        $ct = if ($cur.ControlType) { $cur.ControlType.ProgrammaticName } else { "Unknown" }
        if (-not $controlCounts.ContainsKey($ct)) { $controlCounts[$ct] = 0 }
        $controlCounts[$ct]++

        $name = if ($null -ne $cur.Name) { $cur.Name.Trim() } else { "" }
        if ($name.Length -gt 0) { $script:namedNodes++ }
        if ($cur.IsKeyboardFocusable) { $script:keyboardFocusableNodes++ }

        foreach ($pat in $El.GetSupportedPatterns()) {
            [void]$patternsSet.Add($pat.ProgrammaticName)
        }

        if ($interactiveTypes -contains $ct) {
            if ($name.Length -eq 0) {
                if ($unnamedInteractive.Count -lt 30) {
                    [void]$unnamedInteractive.Add([ordered]@{
                        controlType = $ct
                        automationId = $cur.AutomationId
                        className = $cur.ClassName
                        depth = $Depth
                    })
                }
            } elseif ($sampleInteractive.Count -lt 40) {
                [void]$sampleInteractive.Add([ordered]@{
                    controlType = $ct
                    name = $name
                    automationId = $cur.AutomationId
                })
            }
        }
    } catch {
        # Element may become stale during live UI updates
    }

    try {
        $child = $walker.GetFirstChild($El)
        while ($null -ne $child -and $script:totalNodes -lt $MaxNodes) {
            Walk-UiaNode -El $child -Depth ($Depth + 1)
            $child = $walker.GetNextSibling($child)
        }
    } catch {
        # Ignore transient UIA tree mutation
    }
}

Walk-UiaNode -El $mainWin -Depth 0

$rect = $mainWin.Current.BoundingRectangle
$result = [ordered]@{
    found = $true
    pid = $TargetPid
    windowName = $mainWin.Current.Name
    className = $mainWin.Current.ClassName
    frameworkId = $mainWin.Current.FrameworkId
    nativeWindowHandle = $mainWin.Current.NativeWindowHandle
    isKeyboardFocusable = $mainWin.Current.IsKeyboardFocusable
    highContrastSystemActive = [System.Windows.SystemParameters]::HighContrast
    boundingRect = [ordered]@{
        x = [math]::Round($rect.X, 1)
        y = [math]::Round($rect.Y, 1)
        width = [math]::Round($rect.Width, 1)
        height = [math]::Round($rect.Height, 1)
    }
    totalNodes = $script:totalNodes
    namedNodes = $script:namedNodes
    keyboardFocusableNodes = $script:keyboardFocusableNodes
    maxDepthSeen = $script:maxDepthSeen
    truncated = ($script:totalNodes -ge $MaxNodes)
    controlTypeCounts = $controlCounts
    supportedPatterns = ($patternsSet | Sort-Object)
    unnamedInteractiveCount = $unnamedInteractive.Count
    unnamedInteractiveSamples = $unnamedInteractive
    sampleInteractiveControls = $sampleInteractive
}

$result | ConvertTo-Json -Depth 6
