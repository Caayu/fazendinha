<#
.SYNOPSIS
    Converte as pastas de quadros gravadas por `fazendinha_cozy_hd2d --record <dir>` em vídeos
    MP4 (H.264), usando o codificador de vídeo que já vem no Windows.

.DESCRIPTION
    O gravador do app HD-2D (crates/cozy_hd2d/src/recorder.rs) salva cada clipe como uma pasta
    <dir>\<clipe>\ com um PNG por quadro (0000.png, 0001.png, ...), um quadro a cada 1/30 s de
    jogo. Este script transforma cada uma dessas pastas em <Out>\<clipe>.mp4.

    A codificação usa a API WinRT Windows.Media.Editing.MediaComposition: cada PNG vira um clipe
    de imagem parada com a duração de um quadro, os clipes são enfileirados numa composição e a
    composição é renderizada em MP4. Assim não é preciso instalar nada (nem ffmpeg).

    Só funciona no Windows PowerShell 5.1 (`powershell`), que carrega tipos WinRT pela sintaxe
    [Tipo, Namespace, ContentType = WindowsRuntime]; o PowerShell 7 (`pwsh`) não tem esse suporte.

.PARAMETER Frames
    Pasta raiz da gravação (o <dir> passado a --record). Cada subpasta é um clipe.

.PARAMETER Out
    Pasta de saída dos .mp4 (criada se não existir). Um .mp4 com o mesmo nome é substituído.

.PARAMETER Fps
    Quadros por segundo do vídeo. O padrão 30 casa com o passo fixo de 1/30 s do gravador, o que
    faz o vídeo tocar em velocidade real.

.PARAMETER Bitrate
    Taxa de bits do vídeo, em bits por segundo (padrão 2 500 000 = 2,5 Mbit/s).

.PARAMETER Only
    Se informado, codifica só as pastas cujo nome contém este trecho (sem diferenciar
    maiúsculas de minúsculas).

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\encode-clips.ps1 -Frames <dir> -Out <dir> [-Fps 30] [-Bitrate 2500000] [-Only <trecho do nome>]
#>
param(
    [Parameter(Mandatory = $true)][string]$Frames,
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Fps = 30,
    [int]$Bitrate = 2500000,
    [string]$Only = ''
)
# Qualquer erro de cmdlet (ou exceção de .NET/WinRT) interrompe o script.
$ErrorActionPreference = 'Stop'
# System.Drawing: só para ler largura e altura do primeiro PNG de cada clipe.
Add-Type -AssemblyName System.Drawing
# System.Runtime.WindowsRuntime: traz os métodos `AsTask`, que transformam operações
# assíncronas do WinRT em `Task` do .NET (ver abaixo).
Add-Type -AssemblyName System.Runtime.WindowsRuntime
# Carrega os tipos WinRT usados adiante. Citar o tipo com `ContentType = WindowsRuntime` é o que
# faz o PowerShell 5.1 ler os metadados do WinRT; o valor em si é descartado em $null.
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Storage.StorageFolder, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Media.Editing.MediaComposition, Windows.Media.Editing, ContentType = WindowsRuntime]
$null = [Windows.Media.Editing.MediaClip, Windows.Media.Editing, ContentType = WindowsRuntime]
$null = [Windows.Media.MediaProperties.MediaEncodingProfile, Windows.Media.MediaProperties, ContentType = WindowsRuntime]
$null = [Windows.Media.Transcoding.TranscodeFailureReason, Windows.Media.Transcoding, ContentType = WindowsRuntime]

# As APIs WinRT de arquivo e de vídeo são assíncronas (IAsyncOperation<T> e afins) e o
# PowerShell 5.1 não tem `await`. A saída é convertê-las em `Task` do .NET com
# WindowsRuntimeSystemExtensions.AsTask e esperar a Task. Como `AsTask` tem várias sobrecargas
# genéricas, o script as procura por reflexão, pelo tipo do único parâmetro:
#   $asTaskOp     -> AsTask(IAsyncOperation<T>)                       (resultado sem progresso)
#   $asTaskProg   -> AsTask(IAsyncOperationWithProgress<T, P>)        (resultado com progresso)
#   $asTaskAction -> AsTask(IAsyncAction)                             (sem resultado; não é usado)
# O "`1"/"`2" no nome é como o .NET escreve "tipo genérico com 1/2 parâmetros de tipo".
$ext = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asTaskOp = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$asTaskProg = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperationWithProgress`2' } | Select-Object -First 1
$asTaskAction = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1

# Espera uma operação WinRT terminar e devolve o resultado. `MakeGenericMethod` fixa o T de
# AsTask<T> (o PowerShell não consegue deduzi-lo sozinho), `Wait(-1)` bloqueia sem prazo e
# `Result` é o valor produzido. $type é o tipo do resultado, ex.: [Windows.Storage.StorageFile].
function Wait-Op($op, [Type]$type) {
    $task = $asTaskOp.MakeGenericMethod($type).Invoke($null, @($op))
    $task.Wait(-1) | Out-Null
    $task.Result
}
# Igual a Wait-Op, para operações que também informam progresso: $progress é o tipo do valor de
# progresso (aqui só a renderização do vídeo, que informa um [double]). O progresso é ignorado.
function Wait-OpProgress($op, [Type]$type, [Type]$progress) {
    $task = $asTaskProg.MakeGenericMethod($type, $progress).Invoke($null, @($op))
    $task.Wait(-1) | Out-Null
    $task.Result
}

# Cria a pasta de saída se faltar. A API WinRT de pastas exige caminho absoluto, daí o
# Resolve-Path.
New-Item -ItemType Directory -Force $Out | Out-Null
$outFolder = Wait-Op ([Windows.Storage.StorageFolder]::GetFolderFromPathAsync((Resolve-Path $Out).Path)) ([Windows.Storage.StorageFolder])
# Duração de cada quadro no vídeo. Um tick de TimeSpan vale 100 ns, logo 10 000 000 ticks = 1 s
# e 10 000 000 / $Fps ticks = 1/$Fps s. O [long] arredonda para um número inteiro de ticks
# (a 30 fps: 333 333 ticks, 33,3333 ms por quadro).
$frameTime = [TimeSpan]::FromTicks([long](10000000 / $Fps))

# Um vídeo por subpasta, em ordem alfabética do nome.
foreach ($dir in Get-ChildItem -Directory $Frames | Sort-Object Name) {
    if ($Only -and $dir.Name -notlike "*$Only*") { continue }
    # Quadros em ordem: os nomes têm 4 dígitos com zeros à esquerda, então a ordem alfabética é a
    # numérica. O filtro *.png deixa de fora o events.csv que o gravador põe na mesma pasta.
    $pngs = Get-ChildItem -File -Filter '*.png' $dir.FullName | Sort-Object Name
    if ($pngs.Count -eq 0) { continue }
    # Cronômetro só para relatar quanto tempo real a codificação deste clipe levou.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $comp = New-Object Windows.Media.Editing.MediaComposition
    # O PowerShell 5.1 enxerga a lista de clipes do WinRT como um objeto COM; por isso o `Add` é
    # pego da interface .NET ICollection<MediaClip> e chamado por reflexão.
    $addClip = [System.Collections.Generic.ICollection[Windows.Media.Editing.MediaClip]].GetMethod('Add')
    # Cada PNG vira um clipe de imagem parada que dura $frameTime, enfileirado em ordem.
    foreach ($png in $pngs) {
        $file = Wait-Op ([Windows.Storage.StorageFile]::GetFileFromPathAsync($png.FullName)) ([Windows.Storage.StorageFile])
        $clip = Wait-Op ([Windows.Media.Editing.MediaClip]::CreateFromImageFileAsync($file, $frameTime)) ([Windows.Media.Editing.MediaClip])
        $null = $addClip.Invoke($comp.Clips, @($clip))
    }
    # Perfil de codificação: parte do perfil MP4 pronto "HD720p" e troca o que importa. O tamanho
    # do vídeo é o do primeiro PNG (sem redimensionar), a taxa de quadros é $Fps/1 e a taxa de
    # bits é $Bitrate. A imagem é liberada logo depois (Image.FromFile mantém o arquivo aberto).
    # Obs.: $profile aqui é uma variável comum do script, que esconde a automática $PROFILE.
    $first = [System.Drawing.Image]::FromFile($pngs[0].FullName)
    $profile = [Windows.Media.MediaProperties.MediaEncodingProfile]::CreateMp4([Windows.Media.MediaProperties.VideoEncodingQuality]::HD720p)
    $profile.Video.Width = [uint32]$first.Width
    $profile.Video.Height = [uint32]$first.Height
    $profile.Video.FrameRate.Numerator = [uint32]$Fps
    $profile.Video.FrameRate.Denominator = 1
    $profile.Video.Bitrate = [uint32]$Bitrate
    $first.Dispose()
    # Arquivo de saída <Out>\<clipe>.mp4, substituindo um anterior. A renderização devolve um
    # TranscodeFailureReason (None = deu certo); `Precise` escolhe o algoritmo de corte exato
    # (a alternativa, Fast, é mais rápida e menos exata).
    $name = "$($dir.Name).mp4"
    $target = Wait-Op ($outFolder.CreateFileAsync($name, [Windows.Storage.CreationCollisionOption]::ReplaceExisting)) ([Windows.Storage.StorageFile])
    $result = Wait-OpProgress ($comp.RenderToFileAsync($target, [Windows.Media.Editing.MediaTrimmingPreference]::Precise, $profile)) ([Windows.Media.Transcoding.TranscodeFailureReason]) ([double])
    # Uma linha por vídeo: nome, quadros, duração do vídeo em segundos (quadros / $Fps),
    # resultado da renderização, tamanho em KB e segundos reais gastos na codificação.
    $size = (Get-Item (Join-Path $Out $name)).Length
    Write-Output ("{0}: {1} frames, {2:N1} s, {3}, {4:N0} KB in {5:N0} s" -f $name, $pngs.Count, ($pngs.Count / $Fps), $result, ($size / 1KB), $sw.Elapsed.TotalSeconds)
}
