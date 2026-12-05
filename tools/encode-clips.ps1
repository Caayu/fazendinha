# Encodes frame folders written by `fazendinha_cozy_hd2d --record <dir>` into MP4 (H.264) files
# with the video encoder built into Windows (Windows.Media.Editing.MediaComposition); nothing to
# install. Each sub-folder of <dir> holding 0000.png, 0001.png, ... becomes <out>\<folder>.mp4.
#
#   powershell -ExecutionPolicy Bypass -File tools\encode-clips.ps1 -Frames <dir> -Out <dir> [-Fps 30] [-Bitrate 2500000] [-Only <name part>]
param(
    [Parameter(Mandatory = $true)][string]$Frames,
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Fps = 30,
    [int]$Bitrate = 2500000,
    [string]$Only = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Storage.StorageFolder, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Media.Editing.MediaComposition, Windows.Media.Editing, ContentType = WindowsRuntime]
$null = [Windows.Media.Editing.MediaClip, Windows.Media.Editing, ContentType = WindowsRuntime]
$null = [Windows.Media.MediaProperties.MediaEncodingProfile, Windows.Media.MediaProperties, ContentType = WindowsRuntime]
$null = [Windows.Media.Transcoding.TranscodeFailureReason, Windows.Media.Transcoding, ContentType = WindowsRuntime]

$ext = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asTaskOp = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$asTaskProg = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperationWithProgress`2' } | Select-Object -First 1
$asTaskAction = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1

function Wait-Op($op, [Type]$type) {
    $task = $asTaskOp.MakeGenericMethod($type).Invoke($null, @($op))
    $task.Wait(-1) | Out-Null
    $task.Result
}
function Wait-OpProgress($op, [Type]$type, [Type]$progress) {
    $task = $asTaskProg.MakeGenericMethod($type, $progress).Invoke($null, @($op))
    $task.Wait(-1) | Out-Null
    $task.Result
}

New-Item -ItemType Directory -Force $Out | Out-Null
$outFolder = Wait-Op ([Windows.Storage.StorageFolder]::GetFolderFromPathAsync((Resolve-Path $Out).Path)) ([Windows.Storage.StorageFolder])
$frameTime = [TimeSpan]::FromTicks([long](10000000 / $Fps))

foreach ($dir in Get-ChildItem -Directory $Frames | Sort-Object Name) {
    if ($Only -and $dir.Name -notlike "*$Only*") { continue }
    $pngs = Get-ChildItem -File -Filter '*.png' $dir.FullName | Sort-Object Name
    if ($pngs.Count -eq 0) { continue }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $comp = New-Object Windows.Media.Editing.MediaComposition
    # PowerShell 5.1 sees the WinRT clip list as a COM object: add through the .NET interface.
    $addClip = [System.Collections.Generic.ICollection[Windows.Media.Editing.MediaClip]].GetMethod('Add')
    foreach ($png in $pngs) {
        $file = Wait-Op ([Windows.Storage.StorageFile]::GetFileFromPathAsync($png.FullName)) ([Windows.Storage.StorageFile])
        $clip = Wait-Op ([Windows.Media.Editing.MediaClip]::CreateFromImageFileAsync($file, $frameTime)) ([Windows.Media.Editing.MediaClip])
        $null = $addClip.Invoke($comp.Clips, @($clip))
    }
    $first = [System.Drawing.Image]::FromFile($pngs[0].FullName)
    $profile = [Windows.Media.MediaProperties.MediaEncodingProfile]::CreateMp4([Windows.Media.MediaProperties.VideoEncodingQuality]::HD720p)
    $profile.Video.Width = [uint32]$first.Width
    $profile.Video.Height = [uint32]$first.Height
    $profile.Video.FrameRate.Numerator = [uint32]$Fps
    $profile.Video.FrameRate.Denominator = 1
    $profile.Video.Bitrate = [uint32]$Bitrate
    $first.Dispose()
    $name = "$($dir.Name).mp4"
    $target = Wait-Op ($outFolder.CreateFileAsync($name, [Windows.Storage.CreationCollisionOption]::ReplaceExisting)) ([Windows.Storage.StorageFile])
    $result = Wait-OpProgress ($comp.RenderToFileAsync($target, [Windows.Media.Editing.MediaTrimmingPreference]::Precise, $profile)) ([Windows.Media.Transcoding.TranscodeFailureReason]) ([double])
    $size = (Get-Item (Join-Path $Out $name)).Length
    Write-Output ("{0}: {1} frames, {2:N1} s, {3}, {4:N0} KB in {5:N0} s" -f $name, $pngs.Count, ($pngs.Count / $Fps), $result, ($size / 1KB), $sw.Elapsed.TotalSeconds)
}
