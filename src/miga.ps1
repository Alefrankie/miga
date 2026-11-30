Add-Type -AssemblyName PresentationFramework,PresentationCore,WindowsBase,System.Windows.Forms,System.Drawing
[xml]$layout = @"
__MIGA_XAML__
"@
$form=[Windows.Markup.XamlReader]::Load((New-Object Xml.XmlNodeReader $layout))
foreach($name in 'prevSuggestions','pageLabel','nextSuggestions','suggestToggle','suggestPanel','suggestNote','confirmAll','suggestRows','inspectorGrip','sizeText','reason','tabSummary','tabPreview','tabDetails','actionHint','reveal','paneSummary','panePreview','facts','textFrame','textPreview','iconFrame','iconPreview','iconNote','inspectorBody','crumbs','headerSize','inspector','suggestStrip','suggestTitle','suggestChips','insideTitle','insideList','shareBar','decisionCard','verdictDot','drives','places','recents','recentsCard','findings','findingsTitle','cancelScan','scanFolder','liveMap','preview','previewFrame','open','start','workspace','welcome','up','map','title','zero','enter','address','amount','filename','location','detail','status','phase','meter','progressPanel','remaining','theme','removeFromDetails','removeConfirmed','verdict','contextAction'){
    Set-Variable $name ($form.FindName($name))
}
$thumbnailSource=@'
__MIGA_THUMBNAIL__
'@
$mapBuilderSource=@'
__MIGA_MAPBUILDER__
'@
if($env:MIGA_EXECUTABLE){
    Add-Type -TypeDefinition @'
__MIGA_TASKBAR__
'@
    $form.Add_SourceInitialized({
        param($sender,$eventArgs)
        try{
            $window=[Windows.Interop.WindowInteropHelper]::new($sender).Handle
            [MigaTaskbar]::Attach($window,$env:MIGA_EXECUTABLE)
            setCaptionTheme $window
        }catch{
            [Console]::Error.WriteLine($_.Exception.ToString())
        }
    })
    $icon=[Drawing.Icon]::ExtractAssociatedIcon($env:MIGA_EXECUTABLE)
    if($icon){
        try{$form.Icon=[Windows.Interop.Imaging]::CreateBitmapSourceFromHIcon($icon.Handle,[Windows.Int32Rect]::Empty,[Windows.Media.Imaging.BitmapSizeOptions]::FromEmptyOptions())}
        finally{$icon.Dispose()}
    }
}
$light=@{Surface='#FAF8F6'; Panel='#FFFFFF'; Ink='#222222'; Muted='#6A6A6A'; Line='#EBE7E2'; OverlayEdge='#847971'; Hover='#F4F0EC'; Accent='#D7333F'; OnAccent='#FFFFFF'; Soft='#FBEDEC'; Selection='#D7333F'; Danger='#B42A35'; Safe='#7CC49A'; Review='#F2C46D'; Keep='#E2DCD5'; TileInk='#222222'; SafeSoft='#E3F3EA'; ReviewSoft='#FCEFD3'; KeepSoft='#F1EDE8'; SafeInk='#1F5C3A'; ReviewInk='#6B4A0E'; KeepInk='#4A4440'}
$dark=@{Surface='#181514'; Panel='#221E1C'; Ink='#F4EFEA'; Muted='#B4AAA2'; Line='#3A3330'; OverlayEdge='#95877D'; Hover='#2E2826'; Accent='#FF7A80'; OnAccent='#2A0F11'; Soft='#3B2427'; Selection='#FF7A80'; Danger='#FFADB3'; Safe='#2F6B4B'; Review='#7A5A1E'; Keep='#3A3431'; TileInk='#F8F5F2'; SafeSoft='#1E3A2B'; ReviewSoft='#3D2F14'; KeepSoft='#2E2826'; SafeInk='#A6E3BF'; ReviewInk='#F5D28E'; KeepInk='#D6CCC4'}
$themeFile=Join-Path $env:LOCALAPPDATA 'Miga/theme.txt'
function setCaptionTheme($handle){
    if(!$env:MIGA_EXECUTABLE -or !$handle.ToInt64()){return}
    $background=[Drawing.ColorTranslator]::ToWin32([Drawing.ColorTranslator]::FromHtml($colors.Panel))
    $foreground=[Drawing.ColorTranslator]::ToWin32([Drawing.ColorTranslator]::FromHtml($colors.Ink))
    [MigaTaskbar]::ThemeCaption($handle,$isDark,$background,$foreground)
}
function applyTheme([bool]$useDark){
    $script:isDark=$useDark
    $script:colors=if($useDark){$dark}else{$light}
    foreach($entry in $colors.GetEnumerator()){
        $color=[Windows.Media.ColorConverter]::ConvertFromString($entry.Value)
        $form.Resources[$entry.Key]=[Windows.Media.SolidColorBrush]::new($color)
    }
    $theme.Content=if($useDark){[string][char]0xE706}else{[string][char]0xE708}
    $theme.ToolTip=if($useDark){'Cambiar a tema claro'}else{'Cambiar a tema oscuro'}
    [Windows.Automation.AutomationProperties]::SetName($theme,$theme.ToolTip)
    setCaptionTheme ([Windows.Interop.WindowInteropHelper]::new($form).Handle)
    if($current){drawMap}
}
$theme.Add_Click({
    applyTheme (!$isDark)
    try{
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($themeFile))
        [IO.File]::WriteAllText($themeFile, $(if($isDark){'dark'}else{'light'}))
    }catch{
        $status.Text='Tema aplicado durante esta sesi' + [char]0xf3 + 'n.'
    }
})
$labels=@{Safe='Seguro tras confirmar'; Review='Revisar'; Keep='Conservar'}
$worker=$null
$current=$null
$active=$null
$scanValid=$false
$recycleFractions=@{}
$pendingPrune=$null
$dupWorker=$null
$dupResult=$null
$candidatesFile=$null
$liveParts=@{}
$liveBuilds=@{}
$scanClock=$null
$liveBlocks=@{}
$liveDirty=$false
$liveClock=[Diagnostics.Stopwatch]::StartNew()
$recycleGone=@{}
$movingPaths=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
$usage=@{}
$fileDecisions=@{}
$decisionsFile=Join-Path $env:LOCALAPPDATA "Miga/installers.json"
function fmt($n) {
    foreach($u in @('B','KiB','MiB','GiB','TiB')) {
        if($n -lt 1024 -or $u -eq 'TiB'){return ('{0:0.##} {1}' -f $n,$u)}
        $n = $n / 1024
    }
}

function splitTiles($a,$b,$sum,$w,$h){
    if($a -gt $b -or $sum -le 0){return}
    if($a -eq $b){return @{node=$items[$a];bytes=$sum;count=1}}
    $mid=$a
    $part=[double]$items[$a].bytes
    while($mid+1 -lt $b -and [math]::Abs($sum/2-$part-$items[$mid+1].bytes) -lt [math]::Abs($sum/2-$part)){
        $mid++
        $part += $items[$mid].bytes
    }
    $horizontal=$w -ge $h
    $ratio=$part/$sum
    if($horizontal){
        $first=splitTiles $a $mid $part ($w*$ratio) $h
        $second=splitTiles ($mid+1) $b ($sum-$part) ($w*(1-$ratio)) $h
    }else{
        $first=splitTiles $a $mid $part $w ($h*$ratio)
        $second=splitTiles ($mid+1) $b ($sum-$part) $w ($h*(1-$ratio))
    }
    return @{first=$first;second=$second;horizontal=$horizontal;bytes=$sum;count=($b-$a+1)}
}
function retainTileSplits($tree,$children){
    if(!$tree){return}
    if($tree.node){
        $node=$children[$tree.node.path]
        if($node){return @{node=$node;bytes=[double]$node.bytes;count=1}}
        return
    }
    $first=retainTileSplits $tree.first $children
    $second=retainTileSplits $tree.second $children
    if(!$first){return $second}
    if(!$second){return $first}
    return @{first=$first;second=$second;horizontal=$tree.horizontal;bytes=($first.bytes+$second.bytes);count=($first.count+$second.count)}
}
function placeTiles($tree,$x,$y,$w,$h){
    if(!$tree -or $w -lt 1 -or $h -lt 1){return}
    if($tree.node){
        $rect=[Drawing.Rectangle]::FromLTRB($x,$y,($x+$w),($y+$h))
        $tiles.Add(@{rect=$rect;node=$tree.node})
        return
    }
    $ratio=$tree.first.bytes/$tree.bytes
    if($tree.horizontal){
        $cut=[int]($w*$ratio)
        placeTiles $tree.first $x $y $cut $h
        placeTiles $tree.second ($x+$cut) $y ($w-$cut) $h
    }else{
        $cut=[int]($h*$ratio)
        placeTiles $tree.first $x $y $w $cut
        placeTiles $tree.second $x ($y+$cut) $w ($h-$cut)
    }
}

function readInstalledLocations {
    $locations=@{}
    $keys=@(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    foreach($record in (Get-ItemProperty -Path $keys -ErrorAction SilentlyContinue)){
        if(!$record.DisplayName -or !$record.InstallLocation){continue}
        $reported=[Environment]::ExpandEnvironmentVariables(([string]$record.InstallLocation).Trim().Trim('"'))
        if($reported -notmatch '^[a-zA-Z]:\\'){continue}
        try{
            $path=[IO.Path]::GetFullPath($reported).TrimEnd([char]92)
            if($path.Length -gt 3 -and $path -ne $env:USERPROFILE -and [IO.Directory]::Exists($path)){
                $locations[$path]=[string]$record.DisplayName
            }
        }catch{}
    }
    return $locations
}
function findInstallation($path,$locations){
    for($candidate=$path; $candidate; $candidate=[IO.Path]::GetDirectoryName($candidate)){
        if($locations.ContainsKey($candidate)){return $locations[$candidate]}
    }
}
function isManaged($node){
    foreach($managed in @($env:windir,$env:ProgramFiles,${env:ProgramFiles(x86)},$env:ProgramData,$env:APPDATA,$env:LOCALAPPDATA)){
        if(!$managed){continue}
        $base=$managed.TrimEnd('\')
        if($node.path -eq $base -or $node.path.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase)){return $true}
    }
    return $false
}
function installerKind($node){
    if($node.dir -or $node.cargo -or $node.protected){return}
    $extension=[IO.Path]::GetExtension($node.name)
    if($extension -in '.msi','.msix','.msixbundle','.appx','.appxbundle'){return 'Paquete'}
    if($extension -eq '.exe' -and $node.name -match '(?:setup|installer|instalador)(?=[._ -]|[0-9])'){
        return 'Posible'
    }
}
# Record positive observations only. Some processes deny module enumeration.
function readWindowsUsage {
    $observed=@{}
    $readable=0
    $unavailable=0
    $scopePrefix=$root.TrimEnd([char]92)+[char]92
    foreach($process in [Diagnostics.Process]::GetProcesses()){
        try{
            $owner='{0} (PID {1})' -f $process.ProcessName,$process.Id
            $modules=$process.Modules
            if(!$modules.Count){$unavailable++;continue}
            $readable++
            foreach($module in $modules){
                $path=$module.FileName
                while($path -and $nodes.ContainsKey($path)){
                    if(!$observed.ContainsKey($path)){
                        $observed[$path]=[Collections.Generic.HashSet[string]]::new()
                    }
                    [void]$observed[$path].Add($owner)
                    $path=[IO.Path]::GetDirectoryName($path)
                }
            }
        }catch{
            $unavailable++
        }finally{
            $process.Dispose()
        }
    }
    $script:usage=$observed
    $script:usageSummary="Uso de Windows: $readable procesos consultados, $unavailable no accesibles"
}

function fileStamp($node){
    $file=Get-Item -LiteralPath $node.path -ErrorAction SilentlyContinue
    if($file -is [IO.FileInfo] -and $file.Length -eq $node.bytes){
        return '{0}:{1}:{2}' -f $file.Length,$file.CreationTimeUtc.Ticks,$file.LastWriteTimeUtc.Ticks
    }
}
function saveFileDecisions {
    try{
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($decisionsFile))
        $json=ConvertTo-Json -InputObject $fileDecisions -Compress
        [IO.File]::WriteAllText($decisionsFile,$json)
    }catch{
        $status.Text='La confirmación se conserva durante esta sesion.'
    }
}
function originalCopyPath($path){
    $stem=[IO.Path]::GetFileNameWithoutExtension($path)
    $base=$stem -replace '(?i)(?:(?:\s+-\s+|\s+)Copy(?:\s*\(\d+\))?)+$',''
    if($base -and $base -ne $stem){
        return [IO.Path]::Combine([IO.Path]::GetDirectoryName($path),$base+[IO.Path]::GetExtension($path))
    }
}
function mapState($node){
    if($node.protected -or $node.hasManaged -or $usage.ContainsKey($node.path)){return 'Keep'}
    if($node.keptOriginal){return 'Keep'}
    if($node.copyPath){
        if(!$node.copyVerified){return 'Keep'}
        if($confirmed[$node.path] -eq $node.copyPath){return 'Safe'}
        return 'Review'
    }
    if($node.group){
        $kept=$keep[$node.group]
        if($kept -eq $node.path){return 'Keep'}
        if($kept -and $confirmed[$node.path] -eq $kept){return 'Safe'}
        return 'Review'
    }
    if($node.stamp -and $fileDecisions[$node.path] -eq $node.stamp){return 'Safe'}
    if($confirmed[$node.path]){return 'Safe'}
    if($node.buildRoot -or $node.appCache -or $node.installer -or $node.library){
        return 'Review'
    }
    if($node.hasReview){return 'Review'}
    return 'Keep'
}
function updateQuickConfirm($block,$state){
    $content=$block.Child.Children[0]
    if($content -isnot [Windows.Controls.DockPanel]){return}
    $button=$content.Children[0]
    $node=$block.Tag
    $eligible=!$node.protected -and !$node.hasManaged -and !$usage.ContainsKey($node.path) -and $node.path -ne $root
    if($node.keptOriginal){$eligible=$false}
    elseif($node.copyPath){$eligible=$eligible -and $node.copyVerified}
    elseif($node.group){
        $kept=$keep[$node.group]
        $eligible=$eligible -and $kept -and $kept -ne $node.path
    }else{
        $eligible=$eligible -and ($node.buildRoot -or !$node.cargo)
    }
    $button.Visibility=if($eligible){'Visible'}else{'Collapsed'}
    $button.IsEnabled=$scanValid -and !$worker -and !$recycleJob
    $button.Content=if($state -eq 'Safe'){[string][char]0xE73E}else{[string][char]0xE930}
    $button.ToolTip=if($state -eq 'Safe'){'Retirar mi confirmación'}elseif($node.copyVerified){'Confirmo que puedo eliminar esta copia'}elseif($node.group){'Confirmo que esta ruta no se usa'}elseif($node.buildRoot){'Puedo recompilar y revisé el contenido'}elseif($node.installer){'Confirmo que puedo recuperar el instalador'}elseif($node.dir){'Confirmo que puedo eliminar toda la carpeta'}else{'Confirmo que puedo eliminarlo'}
    [Windows.Automation.AutomationProperties]::SetName($button,$button.ToolTip)
}
$imageExtensions='.jpg','.jpeg','.png','.gif','.bmp','.tif','.tiff','.ico','.webp','.heic','.jfif'
function loadImage($path,[int]$width){
    $bitmap=[Windows.Media.Imaging.BitmapImage]::new()
    $bitmap.BeginInit()
    $bitmap.CacheOption='OnLoad'
    $bitmap.CreateOptions='IgnoreColorProfile'
    if($width){$bitmap.DecodePixelWidth=$width}
    $bitmap.UriSource=[Uri]::new($path)
    $bitmap.EndInit()
    $bitmap.Freeze()
    return $bitmap
}
$textExtensions='.txt','.md','.json','.log','.csv','.xml','.yml','.yaml','.ini','.cfg','.toml','.ps1','.js','.ts','.tsx','.jsx','.py','.rs','.cs','.java','.go','.html','.css','.sql','.sh','.bat','.cmd','.env','.gitignore'
function windowsThumbnail($path,[bool]$iconOnly){
    try{
        if(!('MigaThumbnail' -as [type])){Add-Type -TypeDefinition $thumbnailSource -ReferencedAssemblies PresentationCore,WindowsBase,System.Xaml}
        return [MigaThumbnail]::Get($path,256,$iconOnly)
    }catch{return $null}
}
function showPreview($node){
    foreach($frame in $previewFrame,$textFrame,$iconFrame){$frame.Visibility='Collapsed'}
    $preview.Source=$null;$iconPreview.Source=$null;$textPreview.Text=''
    $extension=[IO.Path]::GetExtension($node.name).ToLowerInvariant()
    if(!$node.dir -and $extension -in $imageExtensions){
        # OnLoad reads the file once and releases it, so the image can still go to the Recycle Bin.
        try{$preview.Source=loadImage $node.path 640;$previewFrame.Visibility='Visible';return}catch{}
    }
    if(!$node.dir -and ($extension -in $textExtensions -or $node.name -in 'LICENSE','README','Dockerfile','Makefile')){
        try{
            $stream=[IO.File]::Open($node.path,'Open','Read','ReadWrite,Delete')
            try{
                $buffer=New-Object byte[] ([Math]::Min(16384,[Math]::Max(0,$stream.Length)))
                $read=$stream.Read($buffer,0,$buffer.Length)
            }finally{$stream.Dispose()}
            $text=[Text.Encoding]::UTF8.GetString($buffer,0,$read)
            $lines=@($text.Replace("`r",'').Split("`n") | Select-Object -First 30)
            $textPreview.Text=($lines -join "`n")
            $textFrame.Visibility='Visible'
            return
        }catch{}
    }
    # PDFs, videos and documents get the thumbnail the File Explorer shows; anything else its icon.
    $image=if($node.dir){$null}else{windowsThumbnail $node.path $false}
    $big=[bool]$image
    if(!$image){$image=windowsThumbnail $node.path $true}
    if($image){
        $iconPreview.Source=$image
        $iconPreview.Width=if($big){300}else{96};$iconPreview.Height=if($big){220}else{96}
        $iconNote.Text=if($node.dir){'Carpeta'}elseif($big){''}else{'Sin vista previa para este tipo de archivo'}
        $iconFrame.Visibility='Visible'
    }
}
function animateModal($window){
    if(![Windows.SystemParameters]::ClientAreaAnimation){return}
    $window.Add_Loaded({param($sender,$eventArgs) fadeOpacity $sender .25 1 170})
}
function dismissModal($window,[bool]$accepted){
    if(!$window.IsEnabled){return}
    if(![Windows.SystemParameters]::ClientAreaAnimation){$window.DialogResult=$accepted;return}
    $window.IsEnabled=$false
    fadeOpacity $window 1 0 140
    $timer=[Windows.Threading.DispatcherTimer]::new()
    $timer.Interval=[TimeSpan]::FromMilliseconds(145)
    $timer.Add_Tick({
        $timer.Stop()
        if($window.IsVisible){$window.DialogResult=$accepted}
    }.GetNewClosure())
    $timer.Start()
}
function openImageViewer($path){
    try{$full=loadImage $path 0}catch{$status.Text="No se pudo abrir la imagen: $($_.Exception.GetBaseException().Message)";return}
    $viewer=[Windows.Window]::new()
    $viewer.Owner=$form
    $viewer.Title=[IO.Path]::GetFileName($path)
    $viewer.WindowStyle='None'
    $viewer.WindowState='Maximized'
    $viewer.ShowInTaskbar=$false
    $viewer.AllowsTransparency=$true
    $viewer.Background=[Windows.Media.SolidColorBrush]::new([Windows.Media.Color]::FromArgb(235,10,12,16))
    $grid=[Windows.Controls.Grid]::new()
    $image=[Windows.Controls.Image]::new()
    $image.Source=$full
    $image.Stretch='Uniform'
    $image.Margin=[Windows.Thickness]::new(48)
    $image.RenderTransformOrigin=[Windows.Point]::new(.5,.5)
    [Windows.Media.RenderOptions]::SetBitmapScalingMode($image,'HighQuality')
    $zoom=[Windows.Media.ScaleTransform]::new()
    $pan=[Windows.Media.TranslateTransform]::new()
    $group=[Windows.Media.TransformGroup]::new()
    $group.Children.Add($zoom);$group.Children.Add($pan)
    $image.RenderTransform=$group
    $caption=[Windows.Controls.TextBlock]::new()
    $caption.Text="$([IO.Path]::GetFileName($path))   ·   $($full.PixelWidth) × $($full.PixelHeight)   ·   Rueda o +/− para acercar · Arrastra o usa las flechas para mover · Esc para cerrar"
    $caption.Foreground=[Windows.Media.Brushes]::Gainsboro
    $caption.FontSize=12
    $caption.Margin=[Windows.Thickness]::new(0,0,0,16)
    $caption.HorizontalAlignment='Center'
    $caption.VerticalAlignment='Bottom'
    [void]$grid.Children.Add($image)
    [void]$grid.Children.Add($caption)
    $viewer.Content=$grid
    $state=@{drag=$null;zoom=$zoom;pan=$pan;image=$image;viewer=$viewer}
    $viewer.Add_KeyDown({
        param($sender,$e)
        switch -Regex ([string]$e.Key){
            '^(Add|OemPlus)$' {$state.zoom.ScaleX=[Math]::Min(12,$state.zoom.ScaleX*1.2)}
            '^(Subtract|OemMinus)$' {$state.zoom.ScaleX=[Math]::Max(1,$state.zoom.ScaleX/1.2)}
            '^Left$' {$state.pan.X-=24}
            '^Right$' {$state.pan.X+=24}
            '^Up$' {$state.pan.Y-=24}
            '^Down$' {$state.pan.Y+=24}
            '^Escape$' {dismissModal $sender $false}
            default {return}
        }
        $state.zoom.ScaleY=$state.zoom.ScaleX
        if($state.zoom.ScaleX -eq 1){$state.pan.X=0;$state.pan.Y=0}
        $e.Handled=$true
    }.GetNewClosure())
    $viewer.Add_MouseWheel({
        param($s,$e)
        $factor=if($e.Delta -gt 0){1.2}else{1/1.2}
        $next=[Math]::Min(12,[Math]::Max(1,$state.zoom.ScaleX*$factor))
        $state.zoom.ScaleX=$next;$state.zoom.ScaleY=$next
        if($next -eq 1){$state.pan.X=0;$state.pan.Y=0}
    }.GetNewClosure())
    $viewer.Add_MouseLeftButtonDown({
        param($s,$e)
        if($e.ClickCount -eq 2){dismissModal $s $false;return}
        $state.drag=@{point=$e.GetPosition($s);x=$state.pan.X;y=$state.pan.Y}
        [void]$s.CaptureMouse()
    }.GetNewClosure())
    $viewer.Add_MouseMove({
        param($s,$e)
        if(!$state.drag){return}
        $p=$e.GetPosition($s)
        $state.pan.X=$state.drag.x+$p.X-$state.drag.point.X
        $state.pan.Y=$state.drag.y+$p.Y-$state.drag.point.Y
    }.GetNewClosure())
    $viewer.Add_MouseLeftButtonUp({param($s,$e) $state.drag=$null;$s.ReleaseMouseCapture()}.GetNewClosure())
    animateModal $viewer
    [void]$viewer.ShowDialog()
}
function selectItem($node) {
    if(!$node){return}
    $script:active=$node
    $removeFromDetails.IsEnabled=canRecycle $node
    $parentBytes=if($node.path -eq $current.path){$null}else{[double]$current.bytes}
    $amount.Text=if($parentBytes){"$(fmt $node.bytes) · $([Math]::Round(100*$node.bytes/$parentBytes)) % de $($current.name)"}else{"$(fmt $node.bytes) · $(if($node.dir){'Carpeta'}else{'Archivo'})"}
    $shareBar.Width=if($parentBytes){[Math]::Max(2,308*$node.bytes/$parentBytes)}else{308}
    showInside $node
    $filename.Text=$node.name
    $location.Text=$node.path
    showPreview $node
    $enter.Visibility=if($node.dir -and $node.path -ne $current.path){'Visible'}else{'Collapsed'}
    $contextAction.Visibility='Collapsed'
    $state=mapState $node
    $verdict.Text=$labels[$state]
    $decisionCard.SetResourceReference([Windows.Controls.Border]::BackgroundProperty,"$($state)Soft")
    $verdict.SetResourceReference([Windows.Controls.TextBlock]::ForegroundProperty,"$($state)Ink")
    $verdictDot.SetResourceReference([Windows.Shapes.Shape]::FillProperty,$state)
    if($usage.ContainsKey($node.path)){
        $verdict.Text='Conservar: uso detectado por Windows'
        $owners=@($usage[$node.path] | Sort-Object)
        $detail.Text="Windows muestra un ejecutable o módulo cargado en esta ruta o dentro de ella.`n`nProcesos ($($owners.Count)):`n"+($owners -join "`n")
    }elseif($node.installation){
        $verdict.Text='Conservar: aplicación registrada'
        $detail.Text="Windows registra esta ruta como parte de $($node.installation). Usa la desinstalación de Windows si quieres retirar el programa."
    }elseif($node.appCache){
        $contextAction.Visibility='Visible'
        $contextAction.Content=if($state -eq 'Safe'){'Retirar mi confirmación'}else{'Cerré la aplicación y puede volver a crear esta caché'}
        $app=[IO.Path]::GetFileName([IO.Path]::GetDirectoryName($node.path))
        $detail.Text="Caché de $app. La aplicación la vuelve a crear sola cuando la necesita; quitarla no borra tu configuración. Cierra $app antes de moverla, porque podría estar usando estos archivos."
    }elseif($node.protected -or $node.hasManaged){
        $detail.Text='Componente de una aplicación o ubicación administrada. Quitar este elemento puede impedir que un programa funcione.'
    }elseif($node.keptOriginal){
        $detail.Text='Conserva este original. Miga verificó que hay copias con el mismo contenido en esta carpeta.'
    }elseif($node.copyPath){
        if($node.copyVerified){
            $contextAction.Visibility='Visible'
            $contextAction.Content=if($state -eq 'Safe'){'Retirar mi confirmación'}else{'Confirmo que puedo eliminar esta copia'}
            $detail.Text="Miga verificó que esta copia es idéntica al original. Confirma solo si ninguna aplicación necesita la ruta de esta copia.`n`nOriginal: $($node.copyPath)"
        }else{$detail.Text="Miga no pudo verificar un original idéntico en esta carpeta. Conserva la copia.`n`nOriginal esperado: $($node.copyPath)"}
    }elseif($node.group){
        $kept=$keep[$node.group]
        $contextAction.Visibility='Visible'
        if($kept -eq $node.path){$contextAction.Content='Cambiar la copia elegida'}
        elseif(!$kept){$contextAction.Content='Conservar esta copia'}
        elseif($state -eq 'Safe'){$contextAction.Content='Retirar mi confirmación'}
        else{$contextAction.Content='Confirmo que esta ruta no se usa'}
        $picked=if($kept){$kept}else{'elige la copia que quieres conservar'}
        $detail.Text="Contenido idéntico verificado. Confirma que tus programas no usan la ruta que quieres retirar.`n`nCopia elegida: $picked`n`n"+($copies[$node.group] -join "`n")
    }elseif($node.buildRoot -or $node.installer){
        $contextAction.Visibility='Visible'
        if($node.buildRoot){
            $contextAction.Content='Puedo recompilar y revisé el contenido'
            $detail.Text='Compilación de Cargo. Confirma que puedes regenerarla y que no guardaste archivos únicos dentro.'
        }else{
            $contextAction.Content='Confirmo que puedo recuperar el instalador'
            $detail.Text='Confirma que es un instalador que ya usaste y que puedes volver a descargar esta versión o tienes otra copia.'
        }
        if($state -eq 'Safe'){$contextAction.Content='Retirar mi confirmación'}
    }elseif($node.dir -and !$node.cargo -and $node.path -ne $root){
        $contextAction.Visibility='Visible'
        $contextAction.Content=if($state -eq 'Safe'){'Retirar mi confirmación'}else{'Confirmo que puedo eliminar toda la carpeta'}
        $detail.Text='Confirma solo si revisaste todo el contenido y sabes que ninguna aplicación lo necesita. La carpeta se moverá completa.'
        if($node.hasProtected){$detail.Text+="`n`nContiene DLL u otros componentes que podrían pertenecer a un programa."}
    }elseif($node.hasReview){$detail.Text='Esta carpeta contiene elementos para revisar. Ábrela para ver los bloques individuales.'}
    elseif(!$node.dir -and !$node.cargo){
        $contextAction.Visibility='Visible'
        if($state -eq 'Safe'){
            $contextAction.Content='Retirar mi confirmación'
            $detail.Text='Confirmaste que puedes prescindir de este archivo.'
        }else{
            $contextAction.Content='Confirmo que puedo eliminarlo'
            if($node.library){
                $detail.Text='Windows no muestra esta biblioteca cargada ni dentro de una instalación registrada. Confirma solo si sabes que ninguna aplicación la necesita.'
            }else{$detail.Text='Miga no reconoce este archivo. Confirma solo si sabes para qué sirve y puedes prescindir de él.'}
        }
    }else{$detail.Text='Conserva este elemento hasta saber para qué sirve y si alguna aplicación lo necesita.'}
    finishInspector $node $state
    foreach($block in $map.Children){
        $tileState=mapState $block.Tag
        $block.Background=$colors[$tileState]
        $block.ToolTip=$block.Tag.name+" | "+$labels[$tileState]
        updateQuickConfirm $block $tileState
        $block.BorderBrush=if($block.Tag.path -eq $node.path){$colors.Selection}else{'Transparent'}
    }
}
function navigate($node){
    $previous=$layoutTree
    $sameFolder=$current -and $current.path -eq $node.path
    if(!$sameFolder -and !$pendingRemoved -and [Windows.SystemParameters]::ClientAreaAnimation){
        # Entering another folder: the new map settles in from slightly larger, fading up.
        $map.RenderTransformOrigin=[Windows.Point]::new(.5,.5)
        $zoom=[Windows.Media.ScaleTransform]::new()
        $map.RenderTransform=$zoom
        $ease=[Windows.Media.Animation.ExponentialEase]::new()
        $ease.EasingMode='EaseOut'
        $ease.Exponent=5
        $grow=[Windows.Media.Animation.DoubleAnimation]::new(1.03,1,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(320)))
        $grow.EasingFunction=$ease
        $zoom.BeginAnimation([Windows.Media.ScaleTransform]::ScaleXProperty,$grow)
        $zoom.BeginAnimation([Windows.Media.ScaleTransform]::ScaleYProperty,$grow)
        fadeOpacity $map 0 1 260
    }
    $script:layoutTree=$null
    $script:current=$node
    $workspace.Visibility='Visible'
    $welcome.Visibility='Collapsed'
    $title.Text=$node.name
    updateCrumbs $node
    updateSuggestions $node
    $title.ToolTip=$node.path
    $address.Text=$node.path
    $up.IsEnabled=$node.path -ne $root
    $script:items=@($node.children | Where-Object bytes -gt 0 | Sort-Object bytes -Descending)
    if($pendingRemoved -and $sameFolder -and $previous){
        $children=@{}
        foreach($child in $items){$children[$child.path]=$child}
        $retained=retainTileSplits $previous $children
        if($retained.count -eq $items.Count){$script:layoutTree=$retained}
    }
    selectItem $node
    drawMap
}
function fadeOpacity($element,[double]$from,[double]$to,[int]$milliseconds){
    if(![Windows.SystemParameters]::ClientAreaAnimation){return}
    $duration=[Windows.Duration]::new([TimeSpan]::FromMilliseconds($milliseconds))
    $animation=[Windows.Media.Animation.DoubleAnimation]::new($from,$to,$duration)
    $ease=[Windows.Media.Animation.QuadraticEase]::new()
    $ease.EasingMode='EaseOut'
    $animation.EasingFunction=$ease
    $animation.FillBehavior='Stop'
    $element.Opacity=$to
    $element.BeginAnimation([Windows.UIElement]::OpacityProperty,$animation)
}
function populateMovingFragments($panel,$block){
    # Rounded squares in the tile's color, placed on whole pixels over a dark base.
    # Each one switches off in a shuffled order, like a defragmenter clearing blocks.
    $w=[double]$block.Width+4
    $h=[double]$block.Height+4
    $pitch=[Math]::Max(9,[Math]::Sqrt(($w*$h)/100))
    $columns=[int][Math]::Max(1,[Math]::Floor($w/$pitch))
    $rows=[int][Math]::Max(1,[Math]::Floor($h/$pitch))
    $panel.Background=$colors.Surface
    $panel.ClipToBounds=$true
    $panel.Tag=0
    $fill=if($block.Background){$block.Background}else{$colors.Accent}
    for($r=0; $r -lt $rows; $r++){
        $y0=[Math]::Round($r*$h/$rows); $y1=[Math]::Round(($r+1)*$h/$rows)
        for($c=0; $c -lt $columns; $c++){
            $x0=[Math]::Round($c*$w/$columns); $x1=[Math]::Round(($c+1)*$w/$columns)
            $cell=[Windows.Controls.Border]::new()
            $cell.Background=$fill
            $cell.CornerRadius=[Windows.CornerRadius]::new(2)
            $cell.Width=[Math]::Max(1,$x1-$x0-2)
            $cell.Height=[Math]::Max(1,$y1-$y0-2)
            [Windows.Controls.Canvas]::SetLeft($cell,$x0+1)
            [Windows.Controls.Canvas]::SetTop($cell,$y0+1)
            if([Windows.SystemParameters]::ClientAreaAnimation){
                # Squares still waiting their turn keep blinking until they switch off.
                $blink=[Windows.Media.Animation.DoubleAnimation]::new(1,.35,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(420)))
                $blink.AutoReverse=$true
                $blink.RepeatBehavior=[Windows.Media.Animation.RepeatBehavior]::Forever
                $blink.BeginTime=[TimeSpan]::FromMilliseconds((Get-Random -Maximum 840))
                $cell.BeginAnimation([Windows.UIElement]::OpacityProperty,$blink)
            }
            [void]$panel.Children.Add($cell)
        }
    }
    $count=$rows*$columns
    $panel.Resources['order']=[int[]](0..($count-1) | Sort-Object {Get-Random})
}
function paintMovingTile($block){
    $path=$block.Tag.path
    $indicator=$block.Child.Children[1]
    $moving=$movingPaths.Contains($path)
    $block.IsHitTestVisible=!$moving
    $block.Focusable=!$moving
    $block.Child.Children[0].IsEnabled=!$moving
    $indicator.Visibility=if($moving){'Visible'}else{'Collapsed'}
    if(!$moving){
        # A tile that stays (e.g. Windows refused to move it) must come back fully visible.
        $block.BeginAnimation([Windows.UIElement]::OpacityProperty,$null)
        $block.Opacity=1
        $indicator.Children.Clear()
        $indicator.Tag=0
        return
    }
    if(!$indicator.Children.Count){populateMovingFragments $indicator $block}
    $count=$indicator.Children.Count
    $target=[int][Math]::Floor([double]$recycleFractions[$path]*$count)
    $previous=[int]$indicator.Tag
    if($target -le $previous){return}
    $animate=[Windows.SystemParameters]::ClientAreaAnimation
    $order=$indicator.Resources['order']
    $span=[Math]::Min(900,[Math]::Max(150,18*($target-$previous)))
    # Once Windows has finished, clear what is left quickly so the map refreshes without a pause.
    if([double]$recycleFractions[$path] -ge 1){$span=[Math]::Min($span,220)}
    for($i=$previous; $i -lt $target; $i++){
        $cell=$indicator.Children[$order[$i]]
        if(!$animate){$cell.Opacity=0;continue}
        $duration=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(110))
        $fade=[Windows.Media.Animation.DoubleAnimation]::new($cell.Opacity,0,$duration)
        $fade.BeginTime=[TimeSpan]::FromMilliseconds($span*($i-$previous)/($target-$previous))
        $fade.FillBehavior='HoldEnd'
        $cell.BeginAnimation([Windows.UIElement]::OpacityProperty,$fade)
    }
    $indicator.Tag=$target
    if($target -ge $count -and $animate){
        $vanish=[Windows.Media.Animation.DoubleAnimation]::new(1,0,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(120)))
        $vanish.BeginTime=[TimeSpan]::FromMilliseconds($span+60)
        $vanish.FillBehavior='HoldEnd'
        $block.BeginAnimation([Windows.UIElement]::OpacityProperty,$vanish)
    }
}
function clearMovingTiles {
    $movingPaths.Clear()
    $recycleFractions.Clear()
    $script:recycleFinishClock=$null
    foreach($block in $map.Children){paintMovingTile $block}
}
function tilePositions {
    $positions=@{}
    foreach($block in $map.Children){
        $positions[$block.Tag.path]=[Windows.Rect]::new(
            [Windows.Controls.Canvas]::GetLeft($block),[Windows.Controls.Canvas]::GetTop($block),
            $block.Width,$block.Height)
    }
    return $positions
}
function animateTileLayout($positions){
    if(![Windows.SystemParameters]::ClientAreaAnimation){return}
    $duration=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(580))
    $ease=[Windows.Media.Animation.SineEase]::new()
    $ease.EasingMode='EaseInOut'
    foreach($block in $map.Children){
        $old=$positions[$block.Tag.path]
        if(!$old){fadeOpacity $block 0.15 1 460;continue}
        $dx=$old.X-[Windows.Controls.Canvas]::GetLeft($block)
        $dy=$old.Y-[Windows.Controls.Canvas]::GetTop($block)
        if(!$dx -and !$dy -and $old.Width -eq $block.Width -and $old.Height -eq $block.Height){continue}
        $tracks=@(
            @([Windows.Controls.Canvas]::LeftProperty,$old.X,[Windows.Controls.Canvas]::GetLeft($block)),
            @([Windows.Controls.Canvas]::TopProperty,$old.Y,[Windows.Controls.Canvas]::GetTop($block)),
            @([Windows.FrameworkElement]::WidthProperty,$old.Width,$block.Width),
            @([Windows.FrameworkElement]::HeightProperty,$old.Height,$block.Height)
        )
        foreach($track in $tracks){
            $animation=[Windows.Media.Animation.DoubleAnimation]::new([double]$track[1],[double]$track[2],$duration)
            $animation.EasingFunction=$ease
            $animation.FillBehavior='Stop'
            $block.BeginAnimation($track[0],$animation)
        }
    }
}
function drawMap {
    $map.Children.Clear()
    if(!$current){return}
    $zero.Visibility=if($current.bytes){'Collapsed'}else{'Visible'}
    $script:tiles=New-Object 'Collections.Generic.List[object]'
    $width=[int]$map.ActualWidth
    $height=[int]$map.ActualHeight
    if($width -lt 1 -or $height -lt 1){return}
    if(!$layoutTree){$script:layoutTree=splitTiles 0 ($items.Count-1) $current.bytes $width $height}
    placeTiles $layoutTree 0 0 $width $height
    foreach($tile in $tiles){
        $r=$tile.rect
        if($r.Width -lt 2 -or $r.Height -lt 2){continue}
        $block=New-Object Windows.Controls.Border
        $block.Tag=$tile.node
        $block.Width=[math]::Max(1,$r.Width-3)
        $block.Height=[math]::Max(1,$r.Height-3)
        $block.CornerRadius=2
        $block.Background=$colors[(mapState $tile.node)]
        $block.BorderThickness=2
        $block.BorderBrush=if($active.path -eq $tile.node.path){$colors.Selection}else{'Transparent'}
        $block.ClipToBounds=$true
        $block.Cursor='Hand'
        $layer=[Windows.Controls.Grid]::new()
        $tileContent=$null
        $block.ToolTip=$tile.node.name+' · '+(fmt $tile.node.bytes)
        if($r.Width -gt 58 -and $r.Height -gt 29){
            $stack=New-Object Windows.Controls.StackPanel
            $stack.Margin=if($r.Width -gt 170){15}else{5}
            $label=New-Object Windows.Controls.TextBlock
            $label.Text=$tile.node.name
            $label.Foreground=$colors.TileInk
            $label.FontWeight='SemiBold'
            $label.FontSize=if($r.Width -gt 260 -and $r.Height -gt 110){21}else{13}
            $label.TextTrimming='CharacterEllipsis'
            [void]$stack.Children.Add($label)
            if($r.Height -gt 63){
                $value=New-Object Windows.Controls.TextBlock
                $value.Text=(fmt $tile.node.bytes)+'   ·   '+('{0:P0}' -f ($tile.node.bytes/$current.bytes))
                $value.Foreground=$colors.TileInk
                [void]$stack.Children.Add($value)
            }
            $tileContent=[Windows.Controls.DockPanel]::new()
            $button=[Windows.Controls.Button]::new()
            $button.Tag=$tile.node
            $button.Style=$form.Resources['TileConfirm']
            $button.Foreground=$colors.TileInk
            $button.FontFamily='Segoe MDL2 Assets'
            $button.FontSize=12
            $button.Width=23
            $button.Height=23
            $button.Padding=[Windows.Thickness]::new(0)
            $inset=if($r.Width -gt 170){12}else{2}
            $button.Margin=[Windows.Thickness]::new(0,$inset,$inset,0)
            $button.VerticalAlignment='Top'
            $button.Add_Click({
                param($sender,$eventArgs)
                setConfirmation $sender.Tag
                $eventArgs.Handled=$true
            })
            [Windows.Controls.DockPanel]::SetDock($button,'Right')
            [void]$tileContent.Children.Add($button)
            [void]$tileContent.Children.Add($stack)
        }
        if(!$tileContent){$tileContent=[Windows.Controls.Border]::new()}
        [void]$layer.Children.Add($tileContent)
        $indicator=[Windows.Controls.Canvas]::new()
        [Windows.Controls.Panel]::SetZIndex($indicator,1)
        $indicator.Margin=[Windows.Thickness]::new(-2)
        $indicator.SnapsToDevicePixels=$true
        $indicator.IsHitTestVisible=$false
        [Windows.Automation.AutomationProperties]::SetName($indicator,'Moviendo a la Papelera')
        [void]$layer.Children.Add($indicator)
        $block.Child=$layer
        updateQuickConfirm $block (mapState $tile.node)
        paintMovingTile $block
        $block.Add_MouseLeftButtonDown({
            param($sender,$eventArgs)
            [void]$sender.Focus()
            selectItem $sender.Tag
            if($eventArgs.ClickCount -eq 2 -and $sender.Tag.dir){navigate $sender.Tag}
            $eventArgs.Handled=$true
        })
        $block.Add_GotKeyboardFocus({param($sender,$eventArgs) selectItem $sender.Tag})
        $block.Add_KeyDown({
            param($sender,$eventArgs)
            if($eventArgs.OriginalSource -eq $sender -and $eventArgs.Key -eq 'Enter' -and $sender.Tag.dir){
                navigate $sender.Tag
                $eventArgs.Handled=$true
            }
        })
        $menu=[Windows.Controls.ContextMenu]::new()
        $menu.Style=$form.Resources['TileMenu']
        foreach($key in 'Panel','Line','OverlayEdge','Ink','Hover'){$menu.Resources[$key]=$form.Resources[$key]}
        $remove=[Windows.Controls.MenuItem]::new()
        $remove.Style=$form.Resources['TileMenuItem']
        $remove.Header='Mover a la Papelera'
        $removeIcon=[Windows.Controls.TextBlock]::new()
        $removeIcon.FontFamily='Segoe MDL2 Assets'
        $removeIcon.Text=[char]0xE74D
        $remove.Icon=$removeIcon
        $remove.Tag=$tile.node
        $confirm=[Windows.Controls.MenuItem]::new()
        $confirm.Style=$form.Resources['TileMenuItem']
        $confirm.Tag=$tile.node
        $confirmIcon=[Windows.Controls.TextBlock]::new()
        $confirmIcon.FontFamily='Segoe MDL2 Assets'
        $confirmIcon.Text=[char]0xE73E
        $confirm.Icon=$confirmIcon
        [void]$menu.Items.Add($confirm)
        [void]$menu.Items.Add($remove)
        $menu.Add_Opened({
            param($sender,$eventArgs)
            $confirmItem=$sender.Items[0]
            $removeItem=$sender.Items[1]
            selectItem $confirmItem.Tag
            $confirmItem.Header=$contextAction.Content
            $confirmItem.Visibility=$contextAction.Visibility
            $confirmItem.IsEnabled=$scanValid -and !$worker -and !$recycleJob
            $removeItem.IsEnabled=canRecycle $removeItem.Tag
        })
        $confirm.Add_Click({param($sender,$eventArgs) setConfirmation $sender.Tag})
        $remove.Add_Click({param($sender,$eventArgs) requestRecycle $sender.Tag})
        $block.ContextMenu=$menu
        [Windows.Controls.Canvas]::SetLeft($block,$r.X)
        [Windows.Controls.Canvas]::SetTop($block,$r.Y)
        [void]$map.Children.Add($block)
    }
}
$map.Add_SizeChanged({drawMap})
function drill {if($active.dir -and $active.path -ne $current.path){navigate $active}}
function setConfirmation($node){
    if(!$scanValid -or $worker -or $recycleJob -or !$node -or $node.path -eq $root -or $node.protected -or $node.hasManaged -or $usage.ContainsKey($node.path)){return}
    if($node.keptOriginal){return}
    if($node.copyPath){
        if(!$node.copyVerified){return}
        if((mapState $node) -eq 'Safe'){$confirmed.Remove($node.path)}
        else{$confirmed[$node.path]=$node.copyPath}
    }elseif($node.group){
        $kept=$keep[$node.group]
        if($kept -eq $node.path){
            $keep.Remove($node.group)
            foreach($path in $copies[$node.group]){$confirmed.Remove($path)}
        }elseif(!$kept){$keep[$node.group]=$node.path}
        elseif((mapState $node) -eq 'Safe'){$confirmed.Remove($node.path)}
        else{$confirmed[$node.path]=$kept}
    }elseif($node.buildRoot -or ($node.dir -and !$node.cargo)){$confirmed[$node.path]=!$confirmed[$node.path]}
    elseif(!$node.dir -and !$node.cargo){
        $stamp=fileStamp $node
        if(!$stamp){$status.Text='El archivo cambió. Vuelve a analizar la carpeta.';return}
        $node.stamp=$stamp
        if((mapState $node) -eq 'Safe'){$fileDecisions.Remove($node.path)}
        else{$fileDecisions[$node.path]=$stamp}
        saveFileDecisions
    }
    if($quietConfirm){return}
    updateBulkAction
    selectItem $node
    if($current){updateSuggestions $current}
}
$contextAction.Add_Click({setConfirmation $active})
$enter.Add_Click({drill})
$up.Add_Click({navigate $nodes[[IO.Path]::GetDirectoryName($current.path)]})
$start.Add_Click({$open.RaiseEvent((New-Object Windows.RoutedEventArgs([Windows.Controls.Button]::ClickEvent)))})
function buildMap($outputText) {
    # The tree is built in compiled code (mapbuilder.cs); per-node PowerShell took minutes
    # on large folders. Stamps stay here because they only touch files with a decision.
    if(!('MigaMap' -as [type])){Add-Type -TypeDefinition $mapBuilderSource}
    $installed=readInstalledLocations
    $managedRoots=[string[]]@($env:windir,$env:ProgramFiles,${env:ProgramFiles(x86)},$env:ProgramData,$env:APPDATA,$env:LOCALAPPDATA)
    $building=[MigaMap]::BuildAsync($outputText,$root,$installed,$managedRoots)
    readWindowsUsage
    $result=$building.GetAwaiter().GetResult()
    $script:nodes=$result.Nodes
    $script:copies=$result.Copies
    $script:keep=@{}
    $script:confirmed=@{}
    $safe=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach($path in @($fileDecisions.Keys)){
        $node=$nodes[$path]
        if(!$node -or $node.dir){continue}
        $node.stamp=fileStamp $node
        if($node.stamp -and $fileDecisions[$path] -eq $node.stamp){[void]$safe.Add($path)}
    }
    [MigaMap]::Propagate($nodes,$root,$safe)
    if(!$nodes[$root].name){$nodes[$root].name=$root}
    return @{nodes=$nodes;copies=$copies;usage=$usage;usageSummary=$usageSummary;warnings=$result.Warnings;links=$result.Links}
}
function presentMap($model){
    $script:nodes=$model.nodes
    $script:copies=$model.copies
    $script:usage=$model.usage
    $script:keep=@{}
    $script:confirmed=@{}
    $view=$nodes[$root]
    if($pendingRemoved -and $current -and $nodes.ContainsKey($current.path)){
        $view=$nodes[$current.path]
    }
    navigate $view
    $status.Text="  Tamaño lógico · $(fmt $current.bytes)     |     $($model.warnings) errores de lectura     |     $($model.links) enlaces omitidos     |     $($model.usageSummary)"
}
function startBackground($entry,$definitions,$state){
    $functions=@{}
    foreach($name in $definitions){$functions[$name]=(Get-Item "Function:$name").Definition}
    $runspace=[RunspaceFactory]::CreateRunspace()
    $runspace.ApartmentState='STA'
    $runspace.ThreadOptions='ReuseThread'
    $pipeline=[PowerShell]::Create()
    try{
        $runspace.Open()
        $pipeline.Runspace=$runspace
        [void]$pipeline.AddScript({
            param($entry,$definitions,$state)
            $ErrorActionPreference='Stop'
            foreach($name in $definitions.Keys){Set-Item "Function:$name" ([scriptblock]::Create($definitions[$name]))}
            foreach($key in $state.Keys){Set-Variable -Name $key -Value $state[$key] -Scope Script}
            & $entry
        }).AddArgument($entry).AddArgument($functions).AddArgument($state)
        return @{pipeline=$pipeline;runspace=$runspace;async=$pipeline.BeginInvoke()}
    }catch{
        $pipeline.Dispose()
        $runspace.Dispose()
        throw
    }
}
function endBackground($job){
    try{return $job.pipeline.EndInvoke($job.async)}
    finally{$job.pipeline.Dispose();$job.runspace.Dispose()}
}
function prepareScanResult {buildMap $outputText}
function handOver {
    # The findings column fades and slides away while the inspector and the suggestions
    # arrive from the same side, so the panel visibly becomes the floating card.
    if($progressPanel.Visibility -ne 'Visible'){return}
    if(![Windows.SystemParameters]::ClientAreaAnimation -or $workspace.Visibility -ne 'Visible'){$progressPanel.Visibility='Collapsed';return}
    $ease=[Windows.Media.Animation.ExponentialEase]::new();$ease.EasingMode='EaseOut';$ease.Exponent=5
    $span={param($ms) [Windows.Duration]::new([TimeSpan]::FromMilliseconds($ms))}
    $out=[Windows.Media.Animation.DoubleAnimation]::new(1,0,(& $span 260))
    $out.Add_Completed({$progressPanel.Visibility='Collapsed';$progressPanel.BeginAnimation([Windows.UIElement]::OpacityProperty,$null);$progressPanel.Opacity=1})
    $progressPanel.BeginAnimation([Windows.UIElement]::OpacityProperty,$out)
    foreach($pair in @(@($inspector,'X',48,0),@($suggestStrip,'Y',24,120))){
        $element=$pair[0]
        $move=[Windows.Media.TranslateTransform]::new()
        $element.RenderTransform=$move
        $slide=[Windows.Media.Animation.DoubleAnimation]::new($pair[2],0,(& $span 460))
        $slide.EasingFunction=$ease
        $slide.BeginTime=[TimeSpan]::FromMilliseconds(80+$pair[3])
        $fade=[Windows.Media.Animation.DoubleAnimation]::new(0,1,(& $span 320))
        $fade.BeginTime=$slide.BeginTime
        $fade.FillBehavior='Stop'
        $element.Opacity=1
        $property=if($pair[1] -eq 'X'){[Windows.Media.TranslateTransform]::XProperty}else{[Windows.Media.TranslateTransform]::YProperty}
        $move.BeginAnimation($property,$slide)
        $element.BeginAnimation([Windows.UIElement]::OpacityProperty,$fade)
    }
}
function finishScan($failureMessage){
    if($failureMessage){$status.Text="Error de análisis | $failureMessage"}
    if($failureMessage){$progressPanel.Visibility='Collapsed'}else{handOver}
    clearMovingTiles
    $script:pendingRemoved=$null
    $script:pendingRecycleSummary=$null
    if($worker){$worker.Dispose();$script:worker=$null}
    selectItem $active
    if($current){updateSuggestions $current}
    updateBulkAction
    $open.IsEnabled=$true
    $start.IsEnabled=$true
    $timer.Stop()
}
$dupTimer=New-Object Windows.Threading.DispatcherTimer
$dupTimer.Interval=[TimeSpan]::FromMilliseconds(250)
$dupTimer.Add_Tick({pollDuplicates})
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromMilliseconds(180)
function reportError($record,$where){
    # PowerShell swallows errors raised inside event handlers; record them and say so.
    try{
        $log=Join-Path $env:LOCALAPPDATA 'Miga\errores.log'
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($log))
        Add-Content -LiteralPath $log -Value "[$((Get-Date).ToString('s'))] $where : $($record | Out-String)" -Encoding UTF8
    }catch{}
    $status.Text="Algo falló ($where): $($record.Exception.GetBaseException().Message). Detalle en %LOCALAPPDATA%\Miga\errores.log"
}
function timerTick {
    if($pendingPrune){
        if($recycleFinishClock -and $recycleFinishClock.ElapsedMilliseconds -lt 380){return}
        applyPrune
        return
    }
    if($recycleJob){pollRecycle;return}
    if($mapJob){
        if(!$mapJob.async.IsCompleted){return}
        if($pendingRemoved -and $recycleFinishClock -and $recycleFinishClock.ElapsedMilliseconds -lt 420){return}
        try{
            $model=endBackground $mapJob
            $script:root=$pendingRoot
            $positions=if($pendingRemoved){tilePositions}
            presentMap $model
            if($pendingRemoved){
                animateTileLayout $positions
                $status.Text=$pendingRecycleSummary+' | '+$status.Text.Trim()
            }
            $script:scanValid=$true
            if(!$pendingRemoved){rememberRecent $root $nodes[$root].bytes}
            finishScan $null
            startDuplicates
        }catch{finishScan $_.Exception.GetBaseException().Message}
        finally{$script:mapJob=$null}
        return
    }

    while($lineTask -and $lineTask.IsCompleted){
        $message=$lineTask.Result
        if($null -eq $message){$script:lineTask=$null;break}
        $fields=$message.Split([char]9)
        switch($fields[0]){
            'part' {
                if($fields.Count -ge 4){
                    $liveParts[$fields[3]]=[pscustomobject]@{path=$fields[3];name=$fields[3];dir=($fields[1] -eq '1');bytes=[long]$fields[2]}
                    $script:liveDirty=$true
                }
            }
            'walk' {$phase.Text='Mirando lo que hay…'; $remaining.Text="$(([long]$fields[1]).ToString('N0')) archivos · $(fmt ([long]$fields[2])) · $(elapsed)"}
            'build' {
                if($fields.Count -ge 3){$liveBuilds[$fields[2]]=[long]$fields[1];$script:liveDirty=$true}
            }
            'verify' {
                if($meter.IsIndeterminate){$script:verifyClock=[Diagnostics.Stopwatch]::StartNew()}
                $meter.IsIndeterminate=$false
                $done=[long]$fields[1]; $all=[long]$fields[2]
                $meter.Maximum=[math]::Max(1,$all); $meter.Value=$done
                $phase.Text="Verificando posibles duplicados · $done de $all archivos"
                $remaining.Text="Quedan $($all-$done) por verificar"
                if($done -gt 0 -and $done -lt $all -and $verifyClock.Elapsed.TotalSeconds -gt 2){
                    $seconds=[math]::Ceiling($verifyClock.Elapsed.TotalSeconds*($all-$done)/$done)
                    $remaining.Text+=" · aprox. $seconds s al ritmo actual"
                }
            }
            default {$script:scanError=$message}
        }
        $script:lineTask=$worker.StandardError.ReadLineAsync()
    }
    if($liveDirty -and $liveClock.ElapsedMilliseconds -ge 400){renderLiveMap;renderFindings}
    if(!$worker.HasExited -or $lineTask){return}
    try{
        if($worker.ExitCode -ne 0){throw $scanError}
        $phase.Text='Preparando el mapa…'
        $remaining.Text="$($outTask.Result.Split([char]10).Count.ToString('N0')) elementos · $(elapsed)"
        setScanStep 1
        $remaining.Text=''
        $meter.IsIndeterminate=$true
        $definitions=@('prepareScanResult','buildMap','originalCopyPath','readInstalledLocations','findInstallation','isManaged','installerKind','readWindowsUsage','fileStamp','mapState')
        $state=@{root=$pendingRoot;outputText=$outTask.Result;fileDecisions=$fileDecisions.Clone();usage=@{};mapBuilderSource=$mapBuilderSource}
        $script:mapJob=startBackground 'prepareScanResult' $definitions $state
    }catch{finishScan $_.Exception.GetBaseException().Message}
}
$timer.Add_Tick({try{timerTick}catch{reportError $_ 'temporizador'}})

function renderLiveMap {
    # Draw the map from the running first-level totals the scanner reports, moving each
    # tile from where it was to its new size so the map visibly grows into shape.
    $script:liveDirty=$false
    $script:liveClock=[Diagnostics.Stopwatch]::StartNew()
    $width=[int]$liveMap.ActualWidth
    $height=[int]$liveMap.ActualHeight
    if($width -lt 2 -or $height -lt 2){return}
    $items=@($liveParts.Values | Sort-Object bytes -Descending | Select-Object -First 160)
    $sum=[double](($items | Measure-Object bytes -Sum).Sum)
    if($sum -le 0){return}
    $tiles=New-Object 'Collections.Generic.List[object]'
    placeTiles (splitTiles 0 ($items.Count-1) $sum $width $height) 0 0 $width $height
    $animate=[Windows.SystemParameters]::ClientAreaAnimation
    $duration=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(420))
    $ease=[Windows.Media.Animation.ExponentialEase]::new()
    $ease.EasingMode='EaseOut'
    $ease.Exponent=4
    $seen=@{}
    foreach($tile in $tiles){
        $r=$tile.rect
        if($r.Width -lt 3 -or $r.Height -lt 3){continue}
        $name=$tile.node.name
        $seen[$name]=$true
        $block=$liveBlocks[$name]
        $target=@([double]$r.X,[double]$r.Y,[double]([Math]::Max(1,$r.Width-3)),[double]([Math]::Max(1,$r.Height-3)))
        if(!$block){
            $block=[Windows.Controls.Border]::new()
            $block.CornerRadius=[Windows.CornerRadius]::new(2)
            $block.SetResourceReference([Windows.Controls.Border]::BackgroundProperty,$(if($tile.node.dir){'Keep'}else{'Line'}))
            # Name and running size, both kept current while the scan grows the tile.
            $label=[Windows.Controls.StackPanel]::new()
            $label.Margin=[Windows.Thickness]::new(10,8,10,0)
            $title=textLine $name 12 'Ink' 'SemiBold'
            [void]$label.Children.Add($title)
            $amount=textLine '' 12 'Muted'
            $amount.SetValue([Windows.Documents.Typography]::NumeralAlignmentProperty,[Windows.FontNumeralAlignment]::Tabular)
            [void]$label.Children.Add($amount)
            $block.Child=$label
            [Windows.Controls.Canvas]::SetLeft($block,$target[0])
            [Windows.Controls.Canvas]::SetTop($block,$target[1])
            $block.Width=$target[2]
            $block.Height=$target[3]
            [void]$liveMap.Children.Add($block)
            $liveBlocks[$name]=$block
            if($animate){fadeOpacity $block 0 1 300}
            $label.Children[1].Text=fmt $tile.node.bytes
            $label.Visibility=if($target[2] -gt 70 -and $target[3] -gt 26){'Visible'}else{'Collapsed'}
            $label.Children[1].Visibility=if($target[3] -gt 44){'Visible'}else{'Collapsed'}
            continue
        }
        $tracks=@(
            @([Windows.Controls.Canvas]::LeftProperty,[Windows.Controls.Canvas]::GetLeft($block),$target[0]),
            @([Windows.Controls.Canvas]::TopProperty,[Windows.Controls.Canvas]::GetTop($block),$target[1]),
            @([Windows.FrameworkElement]::WidthProperty,$block.ActualWidth,$target[2]),
            @([Windows.FrameworkElement]::HeightProperty,$block.ActualHeight,$target[3]))
        foreach($track in $tracks){
            $block.SetValue($track[0],$track[2])
            if(!$animate -or [double]::IsNaN($track[1]) -or [Math]::Abs($track[1]-$track[2]) -lt .5){continue}
            $move=[Windows.Media.Animation.DoubleAnimation]::new($track[1],$track[2],$duration)
            $move.EasingFunction=$ease
            $move.FillBehavior='Stop'
            $block.BeginAnimation($track[0],$move)
        }
        if($block.Child){
            $block.Child.Children[1].Text=fmt $tile.node.bytes
            $block.Child.Visibility=if($target[2] -gt 70 -and $target[3] -gt 26){'Visible'}else{'Collapsed'}
            $block.Child.Children[1].Visibility=if($target[3] -gt 44){'Visible'}else{'Collapsed'}
        }
    }
    foreach($name in @($liveBlocks.Keys)){
        if(!$seen.ContainsKey($name)){$liveMap.Children.Remove($liveBlocks[$name]);$liveBlocks.Remove($name)}
    }
}
function stopDuplicates {
    if($dupWorker){
        try{if(!$dupWorker.HasExited){$dupWorker.Kill()}}catch{}
        $dupWorker.Dispose()
        $script:dupWorker=$null
    }
    $dupTimer.Stop()
    $script:dupResult=$null
}
function startDuplicates {
    # The map is already usable. Verify same-size files on a separate scanner process and
    # colour the duplicates in when it finishes.
    if(!$candidatesFile -or !(Test-Path -LiteralPath $candidatesFile)){return}
    if((Get-Item -LiteralPath $candidatesFile).Length -eq 0){Remove-Item -LiteralPath $candidatesFile -ErrorAction SilentlyContinue;return}
    $info=New-Object Diagnostics.ProcessStartInfo
    $info.FileName=$env:MIGA_SCANNER
    $info.Arguments="--dups `"$candidatesFile`""
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    $info.StandardOutputEncoding=[Text.Encoding]::UTF8
    $info.StandardErrorEncoding=[Text.Encoding]::UTF8
    try{
        $script:dupWorker=[Diagnostics.Process]::Start($info)
        $script:dupOut=$dupWorker.StandardOutput.ReadToEndAsync()
        $script:dupLine=$dupWorker.StandardError.ReadLineAsync()
        $script:dupRoot=$root
        $script:dupStatus=$status.Text.Trim()
        $script:dupResult=$null
        $dupTimer.Start()
    }catch{$script:dupWorker=$null}
}
function pollDuplicates {
    if($dupWorker){
        while($dupLine -and $dupLine.IsCompleted){
            $message=$dupLine.Result
            if($null -eq $message){$script:dupLine=$null;break}
            $fields=$message.Split([char]9)
            if($fields[0] -eq 'verify' -and !$recycleJob -and !$worker){
                $status.Text="$dupStatus     |     Buscando duplicados · $($fields[1]) de $($fields[2])"
            }
            $script:dupLine=$dupWorker.StandardError.ReadLineAsync()
        }
        if(!$dupWorker.HasExited -or $dupLine){return}
        $script:dupResult=if($dupWorker.ExitCode -eq 0){$dupOut.Result}else{''}
        $dupWorker.Dispose()
        $script:dupWorker=$null
    }
    # Wait for a deletion or a rescan to settle before touching the map.
    if($recycleJob -or $pendingPrune -or $worker -or $mapJob){return}
    $dupTimer.Stop()
    $text=$dupResult
    $script:dupResult=$null
    if($dupRoot -ne $root -or $null -eq $text){return}
    applyDuplicates $text
}
function applyDuplicates($text){
    $found=[MigaMap]::ApplyDuplicates($nodes,$copies,$text)
    $groups=@($copies.Keys).Count
    $status.Text="$dupStatus     |     $(if($groups){"$groups grupos de duplicados"}else{'Sin duplicados'})"
    if(!$found){return}
    $safe=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach($path in @($fileDecisions.Keys)){
        $node=$nodes[$path]
        if($node -and $node.stamp -and $fileDecisions[$path] -eq $node.stamp){[void]$safe.Add($path)}
    }
    [MigaMap]::Propagate($nodes,$root,$safe)
    drawMap
    selectItem $active
    updateBulkAction
}
function elapsed {
    if(!$scanClock){return '0:00'}
    $t=$scanClock.Elapsed
    return '{0}:{1:00}' -f [int][Math]::Floor($t.TotalMinutes),$t.Seconds
}
function themed($element,$property,$key){$element.SetResourceReference($property,$key);$element}
function glyphBadge($glyph){
    $badge=[Windows.Controls.Border]::new()
    $badge.Width=36;$badge.Height=36
    $badge.CornerRadius=[Windows.CornerRadius]::new(10)
    $badge.HorizontalAlignment='Left'
    [void](themed $badge ([Windows.Controls.Border]::BackgroundProperty) 'Soft')
    $icon=[Windows.Controls.TextBlock]::new()
    $icon.FontFamily='Segoe Fluent Icons, Segoe MDL2 Assets'
    $icon.Text=[string][char]$glyph
    $icon.FontSize=16
    $icon.HorizontalAlignment='Center';$icon.VerticalAlignment='Center'
    [void](themed $icon ([Windows.Controls.TextBlock]::ForegroundProperty) 'Accent')
    $badge.Child=$icon
    return $badge
}
function textLine($text,[double]$size,$key,$weight='Normal'){
    $line=[Windows.Controls.TextBlock]::new()
    $line.Text=$text
    $line.FontSize=$size
    $line.FontWeight=$weight
    $line.TextTrimming='CharacterEllipsis'
    if($key){[void](themed $line ([Windows.Controls.TextBlock]::ForegroundProperty) $key)}
    return $line
}
function showMap($node){
    if(!$node){return}
    $welcome.Visibility='Collapsed'
    $workspace.Visibility='Visible'
    fadeOpacity $workspace .6 1 180
    navigate $node
}
function scanFolderFromWelcome($path){
    if($scanValid -and $root -and $nodes -and [string]::Equals($path.TrimEnd(''),$root.TrimEnd(''),[StringComparison]::OrdinalIgnoreCase)){
        showMap $(if($current){$current}else{$nodes[$root]})
        return
    }
    if(!(Test-Path -LiteralPath $path)){$status.Text="No se encuentra la carpeta: $path";return}
    try{startScan $path}catch{$status.Text="Error al iniciar: $_"}
}
$recentsFile=Join-Path $env:LOCALAPPDATA 'Miga\recientes.json'
function readRecents {
    try{
        if(Test-Path -LiteralPath $recentsFile){
            # ConvertFrom-Json in PowerShell 5 emits a JSON array as one object; unroll it.
            $data=Get-Content -LiteralPath $recentsFile -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
            return @($data | ForEach-Object {$_})
        }
    }catch{}
    return @()
}
function rememberRecent($path,$bytes){
    try{
        $list=@([pscustomobject]@{path=$path;bytes=[long]$bytes;when=(Get-Date).ToString('o')})
        $list+=@(readRecents | Where-Object {$_.path -ne $path} | Select-Object -First 4)
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($recentsFile))
        ConvertTo-Json -InputObject $list -Depth 3 | Set-Content -LiteralPath $recentsFile -Encoding UTF8
    }catch{}
}
function whenText($iso){
    try{$when=[DateTime]::Parse($iso,$null,'RoundtripKind').ToLocalTime()}catch{return ''}
    $days=((Get-Date).Date-$when.Date).Days
    $hour=$when.ToString('HH:mm')
    if($days -eq 0){return "Hoy, $hour"}
    if($days -eq 1){return "Ayer, $hour"}
    return $when.ToString('d MMM, HH:mm',[Globalization.CultureInfo]::GetCultureInfo('es-ES'))
}
function donut([double]$used){
    # Ring of used space: track in the line colour, used share in the accent.
    $size=76;$thick=9;$r=($size-$thick)/2;$c=$size/2
    $grid=[Windows.Controls.Grid]::new();$grid.Width=$size;$grid.Height=$size
    $track=[Windows.Shapes.Ellipse]::new();$track.StrokeThickness=$thick;$track.Margin=[Windows.Thickness]::new($thick/2)
    [void](themed $track ([Windows.Shapes.Shape]::StrokeProperty) 'Line')
    [void]$grid.Children.Add($track)
    $share=[Math]::Min(.9999,[Math]::Max(.0001,$used))
    $angle=2*[Math]::PI*$share
    $end=[Windows.Point]::new($c+$r*[Math]::Sin($angle),$c-$r*[Math]::Cos($angle))
    $figure=[Windows.Media.PathFigure]::new()
    $figure.StartPoint=[Windows.Point]::new($c,$c-$r)
    $figure.Segments.Add([Windows.Media.ArcSegment]::new($end,[Windows.Size]::new($r,$r),0,($share -gt .5),'Clockwise',$true))
    $geometry=[Windows.Media.PathGeometry]::new();$geometry.Figures.Add($figure)
    $arc=[Windows.Shapes.Path]::new();$arc.Data=$geometry;$arc.StrokeThickness=$thick
    $arc.StrokeStartLineCap='Round';$arc.StrokeEndLineCap='Round'
    [void](themed $arc ([Windows.Shapes.Shape]::StrokeProperty) 'Accent')
    [void]$grid.Children.Add($arc)
    return $grid
}
function populateWelcome {
    $drives.Children.Clear()
    if($scanValid -and $current){
        # Coming back from the map: the folder already analysed is one click away.
        $resume=[Windows.Controls.Button]::new()
        $resume.Style=$form.Resources['Card']
        $resume.Margin=[Windows.Thickness]::new(0,0,0,12)
        $line=[Windows.Controls.Grid]::new()
        foreach($w in 'Auto','*','Auto'){
            $col=[Windows.Controls.ColumnDefinition]::new()
            $col.Width=if($w -eq '*'){[Windows.GridLength]::new(1,'Star')}else{[Windows.GridLength]::Auto}
            $line.ColumnDefinitions.Add($col)
        }
        [void]$line.Children.Add((glyphBadge 0xE8B7))
        $text=[Windows.Controls.StackPanel]::new();$text.Margin=[Windows.Thickness]::new(14,0,0,0);$text.VerticalAlignment='Center'
        [Windows.Controls.Grid]::SetColumn($text,1)
        [void]$text.Children.Add((textLine "Seguir con $($current.name)" 15 $null 'SemiBold'))
        $sub=textLine "$(fmt $current.bytes) · el mapa sigue abierto, sin volver a analizar" 12 'Muted';$sub.Margin=[Windows.Thickness]::new(0,3,0,0)
        [void]$text.Children.Add($sub)
        [void]$line.Children.Add($text)
        $arrow=textLine ([string][char]0xE72A) 14 'Accent';$arrow.FontFamily='Segoe Fluent Icons, Segoe MDL2 Assets';$arrow.VerticalAlignment='Center'
        [Windows.Controls.Grid]::SetColumn($arrow,2)
        [void]$line.Children.Add($arrow)
        $resume.Content=$line
        $resume.Add_Click({showMap $current})
        [void]$drives.Children.Add($resume)
    }
    foreach($drive in [IO.DriveInfo]::GetDrives()){
        if(!$drive.IsReady -or $drive.DriveType -notin 'Fixed','Removable','Network'){continue}
        $total=[double]$drive.TotalSize
        if($total -le 0){continue}
        $free=[double]$drive.AvailableFreeSpace
        $card=[Windows.Controls.Border]::new()
        $card.CornerRadius=[Windows.CornerRadius]::new(16)
        $card.BorderThickness=[Windows.Thickness]::new(1)
        $card.Padding=[Windows.Thickness]::new(22)
        $card.Margin=[Windows.Thickness]::new(0,0,0,12)
        [void](themed $card ([Windows.Controls.Border]::BackgroundProperty) 'Panel')
        [void](themed $card ([Windows.Controls.Border]::BorderBrushProperty) 'Line')
        $card.Effect=[Windows.Media.Effects.DropShadowEffect]@{BlurRadius=16;ShadowDepth=3;Direction=270;Opacity=.08}
        $row=[Windows.Controls.Grid]::new()
        foreach($w in 'Auto','*','Auto'){
            $col=[Windows.Controls.ColumnDefinition]::new()
            $col.Width=if($w -eq '*'){[Windows.GridLength]::new(1,'Star')}else{[Windows.GridLength]::Auto}
            $row.ColumnDefinitions.Add($col)
        }
        $ring=donut (($total-$free)/$total)
        [void]$row.Children.Add($ring)
        $text=[Windows.Controls.StackPanel]::new();$text.Margin=[Windows.Thickness]::new(20,0,16,0);$text.VerticalAlignment='Center'
        [Windows.Controls.Grid]::SetColumn($text,1)
        $label=if($drive.VolumeLabel){"$($drive.VolumeLabel) ($($drive.Name.TrimEnd('\')))"}elseif($drive.DriveType -eq 'Fixed'){"Disco local ($($drive.Name.TrimEnd('\')))"}else{"Unidad $($drive.Name.TrimEnd('\'))"}
        [void]$text.Children.Add((textLine $label 18 $null 'SemiBold'))
        $detail=textLine "Te quedan $(fmt ([long]$free)) libres de $(fmt ([long]$total))" 14 'Muted'
        $detail.Margin=[Windows.Thickness]::new(0,3,0,0)
        [void]$text.Children.Add($detail)
        if($drive.DriveType -ne 'Fixed'){
            $note=textLine 'Puedes analizarla, pero la Papelera de Windows no funciona en esta unidad.' 12 'Muted'
            $note.TextWrapping='Wrap';$note.Margin=[Windows.Thickness]::new(0,6,0,0)
            [void]$text.Children.Add($note)
        }
        [void]$row.Children.Add($text)
        $go=[Windows.Controls.Button]::new()
        $go.Style=$form.Resources['Primary']
        $go.Content=if($drive.DriveType -eq 'Fixed'){'Analizar el disco'}else{'Analizar la unidad'}
        $go.VerticalAlignment='Center'
        $go.Tag=$drive.RootDirectory.FullName
        $go.Add_Click({param($sender) scanFolderFromWelcome $sender.Tag})
        [Windows.Controls.Grid]::SetColumn($go,2)
        [void]$row.Children.Add($go)
        $card.Child=$row
        [void]$drives.Children.Add($card)
    }
    while($places.Children.Count -gt 1){$places.Children.RemoveAt(0)}
    $known=@(
        @('Descargas',(Join-Path $env:USERPROFILE 'Downloads'),0xE896,'Donde suelen acumularse instaladores'),
        @('Escritorio',[Environment]::GetFolderPath('Desktop'),0xE7F4,$null),
        @('Documentos',[Environment]::GetFolderPath('MyDocuments'),0xE8A5,$null),
        @('Imágenes',[Environment]::GetFolderPath('MyPictures'),0xE91B,$null),
        @('Vídeos',[Environment]::GetFolderPath('MyVideos'),0xE714,$null))
    $index=0
    foreach($place in $known){
        if(!$place[1] -or !(Test-Path -LiteralPath $place[1])){continue}
        $button=[Windows.Controls.Button]::new()
        $button.Style=$form.Resources['Card']
        $button.Tag=$place[1]
        $button.ToolTip=$place[1]
        [Windows.Automation.AutomationProperties]::SetName($button,"Analizar $($place[0])")
        $stack=[Windows.Controls.StackPanel]::new()
        [void]$stack.Children.Add((glyphBadge $place[2]))
        $name=textLine $place[0] 15 $null;$name.Margin=[Windows.Thickness]::new(0,12,0,0)
        [void]$stack.Children.Add($name)
        $hint=if($place[3]){$place[3]}else{$place[1].Replace($env:USERPROFILE+'\','')}
        $sub=textLine $hint 12 'Muted';$sub.Margin=[Windows.Thickness]::new(0,4,0,0)
        [void]$stack.Children.Add($sub)
        $button.Content=$stack
        $button.Add_Click({param($sender) scanFolderFromWelcome $sender.Tag})
        $places.Children.Insert($index,$button)
        $index++
    }
    $recents.Children.Clear()
    $list=@(readRecents | Where-Object {$_.path} | Select-Object -First 5)
    $recentsCard.Visibility=if($list.Count){'Visible'}else{'Collapsed'}
    foreach($item in $list){
        $button=[Windows.Controls.Button]::new()
        $button.Style=$form.Resources['Row']
        $button.Tag=[string]$item.path
        $button.ToolTip=[string]$item.path
        [Windows.Automation.AutomationProperties]::SetName($button,"Volver a analizar $($item.path)")
        $grid=[Windows.Controls.Grid]::new()
        $grid.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::new(1,'Star')})
        $grid.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::Auto})
        $left=[Windows.Controls.StackPanel]::new()
        $shown=[string]$item.path
        if($shown.Length -gt 28){$shown=[IO.Path]::GetFileName($shown.TrimEnd('\'))}
        [void]$left.Children.Add((textLine $shown 14 $null))
        if(!$left.Children[0].Text){$left.Children[0].Text=[string]$item.path}
        $when=textLine (whenText $item.when) 12 'Muted';$when.Margin=[Windows.Thickness]::new(0,2,0,0)
        [void]$left.Children.Add($when)
        [void]$grid.Children.Add($left)
        $size=textLine (fmt ([long]$item.bytes)) 13 'Muted'
        $size.Margin=[Windows.Thickness]::new(12,0,0,0);$size.VerticalAlignment='Center'
        $size.SetValue([Windows.Documents.Typography]::NumeralAlignmentProperty,[Windows.FontNumeralAlignment]::Tabular)
        [Windows.Controls.Grid]::SetColumn($size,1)
        [void]$grid.Children.Add($size)
        $button.Content=$grid
        $button.Add_Click({param($sender) scanFolderFromWelcome $sender.Tag})
        [void]$recents.Children.Add($button)
    }
}
function findingCard($glyph,$title,$subtitle,$bytes){
    $card=[Windows.Controls.Border]::new()
    $card.CornerRadius=[Windows.CornerRadius]::new(14)
    $card.BorderThickness=[Windows.Thickness]::new(1)
    $card.Padding=[Windows.Thickness]::new(14,12,16,12)
    $card.Margin=[Windows.Thickness]::new(0,0,0,10)
    [void](themed $card ([Windows.Controls.Border]::BackgroundProperty) 'Panel')
    [void](themed $card ([Windows.Controls.Border]::BorderBrushProperty) 'Line')
    $grid=[Windows.Controls.Grid]::new()
    foreach($w in 'Auto','*','Auto'){
        $col=[Windows.Controls.ColumnDefinition]::new()
        $col.Width=if($w -eq '*'){[Windows.GridLength]::new(1,'Star')}else{[Windows.GridLength]::Auto}
        $grid.ColumnDefinitions.Add($col)
    }
    $badge=glyphBadge $glyph;$badge.Width=32;$badge.Height=32;$badge.VerticalAlignment='Center'
    [void]$grid.Children.Add($badge)
    $text=[Windows.Controls.StackPanel]::new();$text.Margin=[Windows.Thickness]::new(12,0,12,0);$text.VerticalAlignment='Center'
    [Windows.Controls.Grid]::SetColumn($text,1)
    [void]$text.Children.Add((textLine $title 14 $null))
    $sub=textLine $subtitle 12 'Muted';$sub.Margin=[Windows.Thickness]::new(0,2,0,0)
    [void]$text.Children.Add($sub)
    [void]$grid.Children.Add($text)
    $size=textLine (fmt $bytes) 14 $null 'SemiBold';$size.VerticalAlignment='Center'
    $size.SetValue([Windows.Documents.Typography]::NumeralAlignmentProperty,[Windows.FontNumeralAlignment]::Tabular)
    [Windows.Controls.Grid]::SetColumn($size,2)
    [void]$grid.Children.Add($size)
    $card.Child=$grid
    return $card
}
function renderFindings {
    # What the scan has found so far: the three largest entries and regenerable builds.
    $findings.Children.Clear()
    $top=@($liveParts.Values | Sort-Object bytes -Descending | Select-Object -First 3)
    $ranks='Lo más grande por ahora','Segundo en tamaño','Tercero en tamaño'
    for($i=0; $i -lt $top.Count; $i++){
        $kind=if($top[$i].dir){'Carpeta'}else{'Archivo'}
        $glyph=if($top[$i].dir){0xE8B7}else{0xE8A5}
        [void]$findings.Children.Add((findingCard $glyph $top[$i].name "$kind · $($ranks[$i])" $top[$i].bytes))
    }
    foreach($build in @($liveBuilds.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 4)){
        $name=$build.Key
        if($pendingRoot -and $name.StartsWith($pendingRoot,[StringComparison]::OrdinalIgnoreCase)){$name=$name.Substring($pendingRoot.Length).TrimStart('\')}
        [void]$findings.Children.Add((findingCard 0xE895 $name 'Compilación que se puede regenerar' $build.Value))
    }
    $findingsTitle.Visibility=if($findings.Children.Count){'Visible'}else{'Collapsed'}
}
function cancelScanNow {
    if(!$worker){return}
    try{if(!$worker.HasExited){$worker.Kill()}}catch{}
    $script:lineTask=$null
    if($candidatesFile){Remove-Item -LiteralPath $candidatesFile -ErrorAction SilentlyContinue}
    finishScan $null
    $status.Text='Análisis cancelado'
    if(!$current){$welcome.Visibility='Visible';populateWelcome}
}
$cancelScan.Add_Click({cancelScanNow})
function showInside($node){
    $insideList.Children.Clear()
    $kids=if($node.dir -and $node.path -ne $current.path){@($node.children | Sort-Object bytes -Descending | Select-Object -First 3)}else{@()}
    $insideTitle.Visibility=if($kids.Count){'Visible'}else{'Collapsed'}
    foreach($kid in $kids){
        $row=[Windows.Controls.Button]::new()
        $row.Style=$form.Resources['Row']
        $row.Tag=$kid
        $grid=[Windows.Controls.Grid]::new()
        $grid.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::Auto})
        $grid.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::new(1,'Star')})
        $grid.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::Auto})
        $dot=[Windows.Shapes.Rectangle]::new();$dot.Width=9;$dot.Height=9;$dot.RadiusX=2;$dot.RadiusY=2;$dot.Margin=[Windows.Thickness]::new(0,0,10,0)
        $dot.SetResourceReference([Windows.Shapes.Shape]::FillProperty,(mapState $kid))
        [void]$grid.Children.Add($dot)
        $name=textLine $kid.name 13 $null;[Windows.Controls.Grid]::SetColumn($name,1)
        [void]$grid.Children.Add($name)
        $size=textLine (fmt $kid.bytes) 12 'Muted';$size.Margin=[Windows.Thickness]::new(10,0,0,0);[Windows.Controls.Grid]::SetColumn($size,2)
        [void]$grid.Children.Add($size)
        $row.Content=$grid
        # Open the folder that holds it, then select it there so it shows on the map.
        $row.Add_Click({param($sender) navigate $nodes[[IO.Path]::GetDirectoryName($sender.Tag.path)]; selectItem $sender.Tag})
        [void]$insideList.Children.Add($row)
    }
}
function goHome {
    $workspace.Visibility='Collapsed'
    $welcome.Visibility='Visible'
    fadeOpacity $welcome .6 1 180
    try{populateWelcome}catch{}
}
function updateCrumbs($node){
    $crumbs.Children.Clear()
    $homeCrumb=[Windows.Controls.Button]::new();$homeCrumb.Style=$form.Resources['Crumb'];$homeCrumb.Content='Inicio'
    $homeCrumb.Add_Click({goHome})
    [void]$crumbs.Children.Add($homeCrumb)
    $chain=[Collections.Generic.List[object]]::new()
    for($item=$node; $item; $item=$nodes[[IO.Path]::GetDirectoryName($item.path)]){
        $chain.Insert(0,$item)
        if($item.path -eq $root){break}
    }
    foreach($item in $chain){
        $sep=textLine '›' 13 'Muted';$sep.Margin=[Windows.Thickness]::new(2,0,2,0);$sep.VerticalAlignment='Center'
        [void]$crumbs.Children.Add($sep)
        if($item -eq $node){
            $here=[Windows.Controls.Button]::new();$here.Style=$form.Resources['Crumb']
            $here.Content=textLine $(if($item.path -eq $root){$item.path}else{$item.name}) 13 'Ink' 'SemiBold'
            $here.Tag=$item
            $here.ToolTip='Volver al mapa'
            $here.Add_Click({param($sender) showMap $sender.Tag})
            [void]$crumbs.Children.Add($here)
        }else{
            $link=[Windows.Controls.Button]::new();$link.Style=$form.Resources['Crumb']
            $link.Content=if($item.path -eq $root){$item.path}else{$item.name}
            $link.Tag=$item
            $link.Add_Click({param($sender) showMap $sender.Tag})
            [void]$crumbs.Children.Add($link)
        }
    }
    $headerSize.Text="$(fmt $node.bytes) · $(@($node.children).Count) elementos"
}
$quietConfirm=$false
$suggestionPage=0
$suggestionsOpen=$false
function confirmButton($pick){
    $state=mapState $pick
    $check=[Windows.Controls.Button]::new()
    $check.Style=$form.Resources['TileConfirm']
    $check.Tag=$pick
    $check.Width=24;$check.Height=24;$check.Padding=[Windows.Thickness]::new(0);$check.VerticalAlignment='Center'
    $check.FontFamily='Segoe MDL2 Assets';$check.FontSize=11
    $check.Content=if($state -eq 'Safe'){[string][char]0xE73E}else{[string][char]0xE930}
    $check.ToolTip=if($state -eq 'Safe'){'Quitar la confirmación'}else{'Confirmar que se puede mover a la Papelera'}
    $check.SetResourceReference([Windows.Controls.Control]::ForegroundProperty,$(if($state -eq 'Safe'){'SafeInk'}else{'Ink'}))
    [Windows.Automation.AutomationProperties]::SetName($check,"$($check.ToolTip): $($pick.name)")
    $check.Add_Click({param($sender,$eventArgs) setConfirmation $sender.Tag; $eventArgs.Handled=$true})
    return $check
}
function keeperFor($group){
    # The copy to keep when none was chosen: the shortest name, usually the original.
    if($keep[$group]){return $keep[$group]}
    return @($copies[$group] | Where-Object {$nodes.ContainsKey($_)} | Sort-Object {[IO.Path]::GetFileName($_).Length},{$_})[0]
}
function bulkConfirmable($pick){
    if(!(canRecycle $pick)){return $false}
    if($pick.group -and (keeperFor $pick.group) -eq $pick.path){return $false}
    return $true
}
function updateSuggestions($node){
    # Where to start: the largest entries here that are not plain keeps.
    $suggestChips.Children.Clear()
    $suggestRows.Children.Clear()
    $all=@($node.children | Where-Object {$_.bytes -gt 0 -and (mapState $_) -ne 'Keep'} | Sort-Object bytes -Descending)
    if(!$all.Count){
        $suggestTitle.Text='Nada que proponer aquí. Todo lo de esta carpeta es mejor conservarlo.'
        $suggestToggle.Visibility='Collapsed';$suggestPanel.Visibility='Collapsed'
        return
    }
    $sum=0L;foreach($pick in $all){$sum+=$pick.bytes}
    $suggestToggle.SetResourceReference([Windows.Controls.Control]::BorderBrushProperty,$(if($suggestionsOpen){'Accent'}else{'Line'}))
    $suggestToggle.Visibility='Visible'
    $suggestToggle.Content=if($suggestionsOpen){'Cerrar ⌄'}else{"Ver todas ($($all.Count)) ⌃"}
    $suggestPanel.Visibility=if($suggestionsOpen){'Visible'}else{'Collapsed'}
    [Windows.Controls.Panel]::SetZIndex($suggestStrip,$(if($suggestionsOpen){20}else{0}))
    $suggestStrip.Effect.Opacity=if($suggestionsOpen){.18}else{0}
    if($suggestionsOpen){
        $suggestTitle.Text="Sugerencias en $($node.name) · $($all.Count) · $(fmt $sum)"
    }else{
        $top=@($all | Select-Object -First 3)
        $topSum=0L;foreach($pick in $top){$topSum+=$pick.bytes}
        $suggestTitle.Text="Empieza por aquí · $(fmt $topSum)"
        foreach($pick in $top){
            $chip=[Windows.Controls.Button]::new();$chip.Style=$form.Resources['Chip'];$chip.Tag=$pick
            $line=[Windows.Controls.StackPanel]::new();$line.Orientation='Horizontal'
            $dot=[Windows.Shapes.Rectangle]::new();$dot.Width=9;$dot.Height=9;$dot.RadiusX=2;$dot.RadiusY=2;$dot.Margin=[Windows.Thickness]::new(0,0,8,0);$dot.VerticalAlignment='Center'
            $dot.SetResourceReference([Windows.Shapes.Shape]::FillProperty,(mapState $pick))
            [void]$line.Children.Add($dot)
            $shortName=if($pick.name.Length -gt 26){$pick.name.Substring(0,24)+'…'}else{$pick.name}
            [void]$line.Children.Add((textLine "$shortName · $(fmt $pick.bytes)" 13 $null))
            $chip.ToolTip=$pick.path
            if(canRecycle $pick){$check=confirmButton $pick;$check.Margin=[Windows.Thickness]::new(10,0,-4,0);[void]$line.Children.Add($check)}
            $chip.Content=$line
            $chip.Add_Click({param($sender) selectItem $sender.Tag})
            [void]$suggestChips.Children.Add($chip)
        }
        return
    }
    $pending=@($all | Where-Object {(bulkConfirmable $_) -and (mapState $_) -ne 'Safe'})
    $done=@($all | Where-Object {(mapState $_) -eq 'Safe'})
    if($pending.Count){
        $pendingSum=0L;foreach($pick in $pending){$pendingSum+=$pick.bytes}
        $confirmAll.Content="Confirmar $($pending.Count) · $(fmt $pendingSum)"
        $confirmAll.Tag='confirm'
        $confirmAll.Visibility='Visible'
    }elseif($done.Count){
        $confirmAll.Content="Quitar las $($done.Count) confirmaciones"
        $confirmAll.Tag='clear'
        $confirmAll.Visibility='Visible'
    }else{$confirmAll.Visibility='Collapsed'}
    $suggestNote.Text='Confirmar no mueve nada todavía: revisa la lista y usa "Mover confirmados" arriba. En duplicados se conserva la copia con el nombre más corto.'
    $pageSize=40
    $pages=[int][Math]::Ceiling($all.Count / $pageSize)
    $script:suggestionPage=[Math]::Min($suggestionPage,$pages-1)
    $prevSuggestions.IsEnabled=$suggestionPage -gt 0
    $nextSuggestions.IsEnabled=$suggestionPage -lt $pages-1
    $pageLabel.Text="Página $($suggestionPage+1) de $pages"
    $pageLabel.Parent.Visibility=if($pages -gt 1){'Visible'}else{'Collapsed'}
    $suggestRows.Parent.ScrollToTop()
    foreach($pick in ($all | Select-Object -Skip ($suggestionPage*$pageSize) -First $pageSize)){
        $row=[Windows.Controls.Button]::new();$row.Style=$form.Resources['Row'];$row.Tag=$pick;$row.ToolTip=$pick.path
        $grid=[Windows.Controls.Grid]::new()
        foreach($w in 'Auto','*','Auto','Auto','Auto'){
            $col=[Windows.Controls.ColumnDefinition]::new()
            $col.Width=if($w -eq '*'){[Windows.GridLength]::new(1,'Star')}else{[Windows.GridLength]::Auto}
            $grid.ColumnDefinitions.Add($col)
        }
        $state=mapState $pick
        $dot=[Windows.Shapes.Rectangle]::new();$dot.Width=10;$dot.Height=10;$dot.RadiusX=3;$dot.RadiusY=3;$dot.Margin=[Windows.Thickness]::new(0,0,12,0);$dot.VerticalAlignment='Center'
        $dot.SetResourceReference([Windows.Shapes.Shape]::FillProperty,$state)
        [void]$grid.Children.Add($dot)
        $name=textLine $pick.name 13 $null;[Windows.Controls.Grid]::SetColumn($name,1)
        [void]$grid.Children.Add($name)
        $label=textLine $labels[$state] 12 'Muted';$label.Margin=[Windows.Thickness]::new(14,0,0,0);[Windows.Controls.Grid]::SetColumn($label,2)
        [void]$grid.Children.Add($label)
        $size=textLine (fmt $pick.bytes) 13 $null 'SemiBold';$size.Margin=[Windows.Thickness]::new(18,0,14,0);$size.MinWidth=80;$size.TextAlignment='Right';[Windows.Controls.Grid]::SetColumn($size,3)
        $size.SetValue([Windows.Documents.Typography]::NumeralAlignmentProperty,[Windows.FontNumeralAlignment]::Tabular)
        [void]$grid.Children.Add($size)
        if(canRecycle $pick){$check=confirmButton $pick}else{$check=[Windows.Controls.Border]::new();$check.Width=24}
        [Windows.Controls.Grid]::SetColumn($check,4);[void]$grid.Children.Add($check)
        $row.Content=$grid
        $row.Add_Click({param($sender) selectItem $sender.Tag})
        [void]$suggestRows.Children.Add($row)
    }
}
$prevSuggestions.Add_Click({$script:suggestionPage--;updateSuggestions $current})
$nextSuggestions.Add_Click({$script:suggestionPage++;updateSuggestions $current})
$suggestToggle.Add_Click({
    $script:suggestionPage=0
    if(!$current){return}
    $startHeight=$suggestPanel.ActualHeight
    $suggestPanel.BeginAnimation([Windows.FrameworkElement]::MaxHeightProperty,$null)
    $script:suggestionsOpen=!$suggestionsOpen
    if(![Windows.SystemParameters]::ClientAreaAnimation){updateSuggestions $current;return}
    if($suggestionsOpen){
        updateSuggestions $current
        $suggestPanel.Measure([Windows.Size]::new([Math]::Max(1,$suggestStrip.ActualWidth-32),[double]::PositiveInfinity))
        $endHeight=$suggestPanel.DesiredSize.Height
    }else{
        $endHeight=0
        $suggestPanel.IsEnabled=$false
        $suggestToggle.Focus() | Out-Null
    }
    $suggestPanel.IsEnabled=$suggestionsOpen
    $slide=[Windows.Media.Animation.DoubleAnimation]::new($startHeight,$endHeight,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(190)))
    $slide.EasingFunction=[Windows.Media.Animation.QuadraticEase]@{EasingMode='EaseOut'}
    $slide.Add_Completed({
        $suggestPanel.BeginAnimation([Windows.FrameworkElement]::MaxHeightProperty,$null)
        $suggestPanel.IsEnabled=$true
        if(!$suggestionsOpen -and $current){updateSuggestions $current}
    })
    $suggestPanel.BeginAnimation([Windows.FrameworkElement]::MaxHeightProperty,$slide)
})
$confirmAll.Add_Click({
    if(!$current){return}
    $all=@($current.children | Where-Object {$_.bytes -gt 0 -and (mapState $_) -ne 'Keep'})
    $script:quietConfirm=$true
    try{
        if($confirmAll.Tag -eq 'confirm'){
            foreach($pick in $all){
                if(!(bulkConfirmable $pick) -or (mapState $pick) -eq 'Safe'){continue}
                if($pick.group -and !$keep[$pick.group]){$keep[$pick.group]=keeperFor $pick.group}
                setConfirmation $pick
            }
        }else{
            foreach($pick in $all){if((mapState $pick) -eq 'Safe' -and (canRecycle $pick)){setConfirmation $pick}}
        }
    }finally{$script:quietConfirm=$false}
    updateBulkAction
    selectItem $active
    updateSuggestions $current
})
$form.Add_PreviewKeyDown({
    param($sender,$eventArgs)
    if($eventArgs.Key -ne 'Back' -or $workspace.Visibility -ne 'Visible' -or !$current -or $current.path -eq $root){return}
    if([Windows.Input.Keyboard]::FocusedElement -is [Windows.Controls.TextBox]){return}
    navigate $nodes[[IO.Path]::GetDirectoryName($current.path)]
    $eventArgs.Handled=$true
})
function friendlyType($node){
    if($node.dir){return 'Carpeta'}
    $extension=[IO.Path]::GetExtension($node.name)
    if(!$extension){return 'Archivo'}
    try{
        $class=[Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey($extension)
        $progId=if($class){$class.GetValue('')}
        if($progId){
            $name=[Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey($progId)
            $label=if($name){$name.GetValue('')}
            if($label){return "$label ($extension)"}
        }
    }catch{}
    return "Archivo $($extension.ToUpperInvariant().TrimStart('.'))"
}
function factRow($label,$value){
    $row=$facts.RowDefinitions.Count
    $facts.RowDefinitions.Add([Windows.Controls.RowDefinition]@{Height=[Windows.GridLength]::Auto})
    $key=textLine $label 12 'Muted';$key.Margin=[Windows.Thickness]::new(0,0,14,6)
    [Windows.Controls.Grid]::SetRow($key,$row);[void]$facts.Children.Add($key)
    $text=textLine $value 12 $null;$text.Margin=[Windows.Thickness]::new(0,0,0,6);$text.TextWrapping='Wrap'
    [Windows.Controls.Grid]::SetRow($text,$row);[Windows.Controls.Grid]::SetColumn($text,1);[void]$facts.Children.Add($text)
}
function finishInspector($node,$state){
    $sizeText.Text=fmt $node.bytes
    # One sentence up top; the full explanation lives in the Detalles tab.
    $full=[string]$detail.Text
    $first=($full -split '(?<=[.!?])\s+|\n',2)[0]
    $reason.Text=if($first){$first}else{$labels[$state]}
    $facts.Children.Clear();$facts.RowDefinitions.Clear();$facts.ColumnDefinitions.Clear()
    $facts.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::Auto})
    $facts.ColumnDefinitions.Add([Windows.Controls.ColumnDefinition]@{Width=[Windows.GridLength]::new(1,'Star')})
    factRow 'Tipo' (friendlyType $node)
    try{
        $info=if($node.dir){[IO.DirectoryInfo]::new($node.path)}else{[IO.FileInfo]::new($node.path)}
        if($info.Exists){
            factRow 'Modificado' $info.LastWriteTime.ToString('d MMM yyyy, HH:mm',[Globalization.CultureInfo]::GetCultureInfo('es-ES'))
            factRow 'Creado' $info.CreationTime.ToString('d MMM yyyy, HH:mm',[Globalization.CultureInfo]::GetCultureInfo('es-ES'))
        }
    }catch{}
    if($node.dir){factRow 'Archivos' ([MigaMap]::CountFiles($node).ToString('N0'))}
    # Actions read as steps: confirm first, then move. The long wording becomes the hint.
    $actionHint.Text=''
    if($contextAction.Visibility -eq 'Visible'){
        $long=[string]$contextAction.Content
        $contextAction.ToolTip=$long
        if($long -eq 'Retirar mi confirmación'){$contextAction.Content='Quitar confirmación'}
        elseif($long -in 'Conservar esta copia','Cambiar la copia elegida'){$contextAction.Content=$long}
        else{$contextAction.Content='Confirmar';$actionHint.Text="Confirmar significa: «$long»."}
    }
    $canMove=[bool]$removeFromDetails.IsEnabled
    $removeFromDetails.Visibility=if($canMove){'Visible'}else{'Collapsed'}
    if($state -eq 'Safe' -and $canMove){
        $removeFromDetails.Style=$form.Resources['Primary'];$removeFromDetails.Foreground=$null
        $contextAction.Style=$form.Resources[[Windows.Controls.Button]]
    }else{
        $removeFromDetails.Style=$form.Resources[[Windows.Controls.Button]];$removeFromDetails.SetResourceReference([Windows.Controls.Control]::ForegroundProperty,'Danger')
        $contextAction.Style=$form.Resources['Primary']
    }
    if(!$canMove -and $contextAction.Visibility -ne 'Visible' -and !$node.dir){$actionHint.Text='Miga no propone quitar este elemento.'}
    $actionHint.Visibility=if($actionHint.Text){'Visible'}else{'Collapsed'}
}
function showTab($which){
    $paneSummary.Visibility=if($which -eq 'summary'){'Visible'}else{'Collapsed'}
    $panePreview.Visibility=if($which -eq 'preview'){'Visible'}else{'Collapsed'}
    $detail.Visibility=if($which -eq 'details'){'Visible'}else{'Collapsed'}
    foreach($pane in $paneSummary,$panePreview,$detail){if($pane.Visibility -eq 'Visible'){fadeOpacity $pane .65 1 160}}
}
$tabSummary.Add_Checked({showTab 'summary'})
$tabPreview.Add_Checked({showTab 'preview'})
$tabDetails.Add_Checked({showTab 'details'})
$reveal.Add_Click({
    if(!$active){return}
    try{Start-Process explorer.exe "/select,`"$($active.path)`""}catch{$status.Text="No se pudo abrir el Explorador: $_"}
})
# Drag the inspector by its grip; remember where it was left.
$inspectorFile=Join-Path $env:LOCALAPPDATA 'Miga\inspector.txt'
$script:inspectorDrag=$null
function placeInspector([double]$left,[double]$top){
    $maxLeft=[Math]::Max(0,$workspace.ActualWidth-$inspector.ActualWidth-8)
    $maxTop=[Math]::Max(0,$workspace.ActualHeight-$inspector.ActualHeight-8)
    $inspector.HorizontalAlignment='Left'
    $inspector.Margin=[Windows.Thickness]::new([Math]::Min($maxLeft,[Math]::Max(8,$left)),[Math]::Min($maxTop,[Math]::Max(8,$top)),0,0)
}
function resetInspector {
    $inspector.HorizontalAlignment='Right'
    $inspector.Margin=[Windows.Thickness]::new(0,28,40,96)
    Remove-Item -LiteralPath $inspectorFile -ErrorAction SilentlyContinue
}
$inspectorGrip.Add_KeyDown({
    param($sender,$e)
    $origin=$inspector.TranslatePoint([Windows.Point]::new(0,0),$workspace)
    switch($e.Key){
        'Left' {placeInspector ($origin.X-16) $origin.Y}
        'Right' {placeInspector ($origin.X+16) $origin.Y}
        'Up' {placeInspector $origin.X ($origin.Y-16)}
        'Down' {placeInspector $origin.X ($origin.Y+16)}
        'Home' {resetInspector}
        default {return}
    }
    $e.Handled=$true
})
$inspectorGrip.Add_MouseLeftButtonDown({
    param($sender,$eventArgs)
    if($eventArgs.ClickCount -eq 2){resetInspector;$eventArgs.Handled=$true;return}
    $origin=$inspector.TranslatePoint([Windows.Point]::new(0,0),$workspace)
    $script:inspectorDrag=@{start=$eventArgs.GetPosition($workspace);left=$origin.X;top=$origin.Y}
    [void]$sender.CaptureMouse()
    $eventArgs.Handled=$true
})
$inspectorGrip.Add_MouseMove({
    param($sender,$eventArgs)
    if(!$inspectorDrag){return}
    $point=$eventArgs.GetPosition($workspace)
    placeInspector ($inspectorDrag.left+$point.X-$inspectorDrag.start.X) ($inspectorDrag.top+$point.Y-$inspectorDrag.start.Y)
})
$inspectorGrip.Add_MouseLeftButtonUp({
    param($sender,$eventArgs)
    if(!$inspectorDrag){return}
    $script:inspectorDrag=$null
    $sender.ReleaseMouseCapture()
    try{
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($inspectorFile))
        [IO.File]::WriteAllText($inspectorFile,"$([int]$inspector.Margin.Left),$([int]$inspector.Margin.Top)")
    }catch{}
})
$workspace.Add_SizeChanged({
    if($inspector.HorizontalAlignment -eq 'Left'){placeInspector $inspector.Margin.Left $inspector.Margin.Top}
})
$workspace.Add_IsVisibleChanged({
    if(!$workspace.IsVisible -or $inspector.HorizontalAlignment -eq 'Left'){return}
    try{
        $script:savedInspector=[IO.File]::ReadAllText($inspectorFile).Split(',')
        $form.Dispatcher.BeginInvoke([Windows.Threading.DispatcherPriority]::Loaded,[action]{placeInspector ([double]$savedInspector[0]) ([double]$savedInspector[1])}) | Out-Null
    }catch{}
})
function setScanStep([int]$step){
    # Mark finished phases with the accent dot, the current one in full ink.
    $names='stepWalk','stepMap'
    for($i=0; $i -lt 2; $i++){
        $label=$form.FindName($names[$i]); $dot=$form.FindName($names[$i]+'Dot')
        $label.FontWeight=if($i -eq $step){'SemiBold'}else{'Normal'}
        $label.SetResourceReference([Windows.Controls.TextBlock]::ForegroundProperty,$(if($i -eq $step){'Ink'}else{'Muted'}))
        $dot.SetResourceReference([Windows.Shapes.Shape]::FillProperty,$(if($i -le $step){'Accent'}else{'Line'}))
        $dot.Opacity=if($i -lt $step){.55}else{1}
    }
}
function startScan($path,$removed=$null,$summary='Movido a la Papelera'){
    # A map job left from a cancelled scan would hold the timer; drop it.
    if($mapJob){try{$mapJob.pipeline.Stop();$mapJob.pipeline.Dispose();$mapJob.runspace.Dispose()}catch{};$script:mapJob=$null}
    if($worker){try{if(!$worker.HasExited){$worker.Kill()};$worker.Dispose()}catch{};$script:worker=$null}
    $script:pendingRoot=$path
    $info=New-Object Diagnostics.ProcessStartInfo
    $info.FileName=$env:MIGA_SCANNER
    # Preserve drive roots and avoid quoting a trailing backslash.
    $info.WorkingDirectory=$pendingRoot
    stopDuplicates
    $script:candidatesFile=Join-Path $env:TEMP "miga-candidatos-$([guid]::NewGuid().ToString('N')).txt"
    $info.Arguments="--map . --candidates `"$candidatesFile`""
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    $info.StandardOutputEncoding=[Text.Encoding]::UTF8
    $info.StandardErrorEncoding=[Text.Encoding]::UTF8
    $script:worker=[Diagnostics.Process]::Start($info)
    $script:outTask=$worker.StandardOutput.ReadToEndAsync()
    $script:scanError=''
    $script:lineTask=$worker.StandardError.ReadLineAsync()
    $script:liveParts=@{}
    $script:liveBuilds=@{}
    $script:scanClock=[Diagnostics.Stopwatch]::StartNew()
    $findings.Children.Clear()
    $findingsTitle.Visibility='Collapsed'
    $script:liveBlocks=@{}
    $script:liveDirty=$false
    $script:liveClock=[Diagnostics.Stopwatch]::StartNew()
    $liveMap.Children.Clear()
    $script:pendingRemoved=$removed
    $script:pendingRecycleSummary=$summary
    $timer.Interval=[TimeSpan]::FromMilliseconds(180)
    $progressPanel.Visibility=if($removed){'Collapsed'}else{'Visible'}
    $phase.Text='Explorando la carpeta…'
    $form.FindName('scanFolder').Text=$pendingRoot
    setScanStep 0
    $remaining.Text='Descubriendo archivos. El total aún es desconocido.'
    $meter.IsIndeterminate=$true
    $status.Text="  Analizando $pendingRoot…"
    $open.IsEnabled=$false; $start.IsEnabled=$false
    $timer.Start()
    $script:scanValid=$false
    $removeFromDetails.IsEnabled=$false
    $removeConfirmed.IsEnabled=$false
    foreach($block in $map.Children){updateQuickConfirm $block (mapState $block.Tag)}
}
$open.Add_Click({
    $dialog=New-Object Windows.Forms.FolderBrowserDialog
    $dialog.ShowNewFolderButton=$false
    try{
        if($dialog.ShowDialog() -eq 'OK'){startScan $dialog.SelectedPath}
    }catch{
        $status.Text="Error al iniciar: $_"
    }finally{$dialog.Dispose()}
})
function canRecycle($node){
    if(!$scanValid -or $worker -or $recycleJob -or !$node -or $node.path -eq $root){return $false}
    if($node.protected -or $node.hasManaged -or $usage.ContainsKey($node.path)){return $false}
    if($node.keptOriginal -or ($node.copyPath -and !$node.copyVerified)){return $false}
    return (!$node.hasProtected -or ($node.dir -and (mapState $node) -eq 'Safe'))
}
function confirmedForRecycle {
    $selected=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach($path in (@($confirmed.Keys)+@($fileDecisions.Keys) | Sort-Object Length)){
        $node=$nodes[$path]
        if(!(canRecycle $node) -or (mapState $node) -ne 'Safe'){continue}
        $parent=[IO.Path]::GetDirectoryName($path)
        while($parent -and !$selected.Contains($parent)){$parent=[IO.Path]::GetDirectoryName($parent)}
        if(!$parent -and $selected.Add($path)){$node}
    }
}
function updateBulkAction {
    if(!$scanValid -or $worker -or $recycleJob){$removeConfirmed.IsEnabled=$false;return}
    $count=@(confirmedForRecycle).Count
    $removeConfirmed.IsEnabled=$count -gt 0
    $bytes=0L
    foreach($item in @(confirmedForRecycle)){$bytes+=$item.bytes}
    $removeConfirmed.Content=if($count){"Mover $count confirmado$(if($count -ne 1){'s'}) · $(fmt $bytes)"}else{'Mover confirmados a la Papelera'}
}
function removeNode($path){
    $node=$nodes[$path]
    if(!$node -or $path -eq $root){return}
    $parent=$nodes[[IO.Path]::GetDirectoryName($path)]
    if($parent){[void]$parent.children.Remove($node)}
    while($parent){
        $parent.bytes-=$node.bytes
        if($parent.path -eq $root){break}
        $parent=$nodes[[IO.Path]::GetDirectoryName($parent.path)]
    }
    $stack=[Collections.Generic.Stack[object]]::new()
    $stack.Push($node)
    while($stack.Count){
        $item=$stack.Pop()
        [void]$nodes.Remove($item.path)
        [void]$keep.Remove($item.path)
        [void]$confirmed.Remove($item.path)
        if($item.group -and $copies[$item.group]){$copies[$item.group]=@($copies[$item.group] | Where-Object {$_ -ne $item.path})}
        if($item.children){foreach($child in $item.children){$stack.Push($child)}}
    }
}
function removalNeedsRescan($paths){
    foreach($path in $paths){
        $stack=[Collections.Generic.Stack[object]]::new()
        if($nodes[$path]){$stack.Push($nodes[$path])}
        while($stack.Count){
            $item=$stack.Pop()
            if($item.group -or $item.copyVerified -or $item.keptOriginal -or (mapState $item) -eq 'Review'){return $true}
            if($item.children){foreach($child in $item.children){$stack.Push($child)}}
        }
    }
    return $false
}
function pruneDuring($paths){
    # Take files Windows already removed out of the map while the rest keep going.
    $positions=tilePositions
    foreach($path in $paths){removeNode $path;[void]$movingPaths.Remove($path)}
    $viewPath=$current.path
    while($viewPath -and !$nodes.ContainsKey($viewPath)){$viewPath=[IO.Path]::GetDirectoryName($viewPath)}
    $script:pendingRemoved=$paths
    try{
        navigate $(if($viewPath){$nodes[$viewPath]}else{$nodes[$root]})
        animateTileLayout $positions
    }finally{$script:pendingRemoved=$null}
    foreach($block in $map.Children){if($movingPaths.Contains($block.Tag.path)){paintMovingTile $block}}
}
function applyPrune {
    # Remove what went to the Recycle Bin from the tree we already have and lay the
    # map out again. Falls back to a full rescan only if that fails.
    $paths=$pendingPrune.paths
    $summary=$pendingPrune.summary
    $script:pendingPrune=$null
    $timer.Stop()
    if(removalNeedsRescan $paths){
        # Duplicates and review marks depend on files that remain. Rescan to get them right.
        refreshAfterRecycle $paths $summary
        return
    }
    try{
        $positions=tilePositions
        foreach($path in $paths){removeNode $path}
        $viewPath=$current.path
        while($viewPath -and !$nodes.ContainsKey($viewPath)){$viewPath=[IO.Path]::GetDirectoryName($viewPath)}
        $view=if($viewPath){$nodes[$viewPath]}else{$nodes[$root]}
        $script:pendingRemoved=$paths
        navigate $view
        animateTileLayout $positions
        $status.Text="$summary | Tamaño lógico · $(fmt $current.bytes)"
    }catch{
        $script:pendingRemoved=$null
        refreshAfterRecycle $paths $summary
        return
    }
    $script:pendingRemoved=$null
    clearMovingTiles
    $open.IsEnabled=$true
    selectItem $active
    updateBulkAction
}
function refreshAfterRecycle($paths,$summary){
    try{
        startScan $root $paths $summary
    }catch{
        $script:scanValid=$false
        $removeFromDetails.IsEnabled=$false
        $removeConfirmed.IsEnabled=$false
        clearMovingTiles
        $status.Text="$summary | No se pudo actualizar el mapa: $_"
    }
}
function confirmRecycle($heading,$summary,$paths){
    [xml]$markup=@"
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        Title="Mover a la Papelera" Width="510" SizeToContent="Height" ResizeMode="NoResize"
        WindowStyle="None" AllowsTransparency="True"
        ShowInTaskbar="False" WindowStartupLocation="CenterOwner" FontFamily="Segoe UI" FontSize="13"
        Background="Transparent" Foreground="{DynamicResource Ink}" UseLayoutRounding="True">
  <Border Background="{DynamicResource Surface}" BorderBrush="{DynamicResource OverlayEdge}" BorderThickness="2"
          CornerRadius="12" Margin="10">
    <Border.Effect><DropShadowEffect BlurRadius="16" ShadowDepth="3" Opacity=".35"/></Border.Effect>
  <DockPanel>
    <Border DockPanel.Dock="Bottom" Padding="20,12"
            BorderBrush="{DynamicResource Line}" BorderThickness="0,1,0,0">
      <StackPanel Orientation="Horizontal" HorizontalAlignment="Right">
        <Button Name="cancel" Content="Cancelar" IsDefault="True" MinWidth="90" Margin="0,0,8,0"/>
        <Button Name="accept" Content="Mover a la Papelera" Foreground="{DynamicResource Danger}" BorderBrush="{DynamicResource Danger}"/>
      </StackPanel>
    </Border>
    <StackPanel Margin="20,18,20,20">
      <DockPanel Name="dialogHeader" Margin="0,0,0,8" Background="Transparent">
        <Button Name="close" DockPanel.Dock="Right" Width="27" Height="27" Padding="0"
                Background="Transparent" BorderBrush="Transparent" AutomationProperties.Name="Cerrar">
          <TextBlock FontFamily="Segoe MDL2 Assets" Text="&#xE711;"/>
        </Button>
        <TextBlock DockPanel.Dock="Left" FontFamily="Segoe MDL2 Assets" Text="&#xE74D;" FontSize="18"
                   Foreground="{DynamicResource Danger}" Margin="0,3,10,0"/>
        <TextBlock Name="heading" FontSize="20" FontWeight="SemiBold" TextWrapping="Wrap"/>
      </DockPanel>
      <TextBlock Name="summary" TextWrapping="Wrap" Foreground="{DynamicResource Muted}" Margin="0,0,0,12"/>
      <Border Background="{DynamicResource Panel}" BorderBrush="{DynamicResource Line}" BorderThickness="1" CornerRadius="5" Padding="10">
        <ScrollViewer MaxHeight="180" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled">
          <TextBlock Name="paths" TextWrapping="Wrap" FontFamily="Consolas"/>
        </ScrollViewer>
      </Border>
    </StackPanel>
  </DockPanel>
  </Border>
</Window>
"@
    $dialog=[Windows.Markup.XamlReader]::Load((New-Object Xml.XmlNodeReader $markup))
    $dialog.Owner=$form
    $dialog.Resources.MergedDictionaries.Add($form.Resources)
    $dialog.FindName('heading').Text=$heading
    $dialog.FindName('summary').Text=$summary
    $dialog.FindName('paths').Text=$paths -join [Environment]::NewLine
    $dialog.Add_Loaded({param($sender,$eventArgs) [void]$sender.FindName('cancel').Focus()})
    $dialog.Add_PreviewKeyDown({param($sender,$e) if($e.Key -eq 'Escape'){$e.Handled=$true;dismissModal $sender $false}})
    $dialog.FindName('cancel').Add_Click({param($sender,$e) dismissModal ([Windows.Window]::GetWindow($sender)) $false})
    $dialog.FindName('close').Add_Click({
        param($sender,$eventArgs)
        dismissModal ([Windows.Window]::GetWindow($sender)) $false
    })
    $dialog.FindName('dialogHeader').Add_MouseLeftButtonDown({
        param($sender,$eventArgs)
        if($eventArgs.ButtonState -eq 'Pressed'){[Windows.Window]::GetWindow($sender).DragMove()}
    })
    $dialog.FindName('accept').Add_Click({
        param($sender,$eventArgs)
        dismissModal ([Windows.Window]::GetWindow($sender)) $true
    })
    animateModal $dialog
    return $dialog.ShowDialog() -eq $true
}
function requestBulkRecycle {
    $selection=@(confirmedForRecycle)
    if(!$selection.Count){return}
    $paths=@($selection | Select-Object -ExpandProperty path)
    $summary='Puedes restaurar estos elementos desde la Papelera de Windows.'
    if(!(confirmRecycle "Mover $($selection.Count) elementos confirmados" $summary $paths)){return}
    beginRecycle $selection $true
}
function recycleInBackground {
    $ready=[Collections.Generic.List[string]]::new()
    $errorMessage=$null
    readWindowsUsage
    foreach($node in $selection){
        try{
            if(!(canRecycle $node)){throw 'Elemento en uso o protegido.'}
            if($node.copyVerified -or ($bulk -and $node.group)){
                $kept=if($node.copyVerified){$node.copyPath}else{$keep[$node.group]}
                $sourceHash=(Get-FileHash -LiteralPath $node.path).Hash
                $keptHash=(Get-FileHash -LiteralPath $kept).Hash
                if($sourceHash -ne $keptHash){throw 'La copia elegida ha cambiado.'}
            }elseif($bulk -and !$node.dir -and (fileStamp $node) -ne $node.stamp){throw 'El archivo ha cambiado.'}
            $ready.Add((validateRecyclePath $node))
        }catch{
            $events.Enqueue(@{path=$node.path})
            $errorMessage=$_.Exception.GetBaseException().Message
        }
    }
    $moved=@()
    if($ready.Count){
        try{
            if(!('MigaRecycle' -as [type])){Add-Type -TypeDefinition $recycleSource}
            $moved=@([MigaRecycle]::Move($ready.ToArray(),$ownerWindow,$events))
        }catch{$errorMessage=$_.Exception.GetBaseException().Message}
    }
    return @{paths=$moved;skipped=($selection.Count-$moved.Count);error=$errorMessage;usage=$usage}
}
function beginRecycle($selection,$bulk){
    try{
        $script:recycleEvents=[Collections.Concurrent.ConcurrentQueue[object]]::new()
        $script:recycleSelection=@($selection)
        $script:recycleCompleted=0
        $script:recycleWork=0
        $script:recycleClock=[Diagnostics.Stopwatch]::StartNew()
        $script:recycleGone=@{}
        $ownerWindow=[Windows.Interop.WindowInteropHelper]::new($form).Handle
        $recycleSource=@"
__MIGA_RECYCLE__
"@
        $state=@{selection=$recycleSelection;bulk=$bulk;events=$recycleEvents;root=$root;nodes=$nodes;ownerWindow=$ownerWindow;recycleSource=$recycleSource;
            scanValid=$scanValid;keep=$keep.Clone();confirmed=$confirmed.Clone();fileDecisions=$fileDecisions.Clone()}
        $definitions=@('recycleInBackground','readWindowsUsage','canRecycle','mapState','fileStamp','validateRecyclePath','reparseTag','readInstalledLocations','findInstallation')
        $script:recycleJob=startBackground 'recycleInBackground' $definitions $state
        foreach($node in $recycleSelection){[void]$movingPaths.Add($node.path)}
        foreach($block in $map.Children){if($movingPaths.Contains($block.Tag.path)){paintMovingTile $block}}
        $status.Text="Papelera | 0 de $($recycleSelection.Count)"
        [void]$form.Dispatcher.Invoke([action]{},[Windows.Threading.DispatcherPriority]::Render)
        $open.IsEnabled=$false
        selectItem $active
        updateBulkAction
        $timer.Interval=[TimeSpan]::FromMilliseconds(60)
        $timer.Start()
    }catch{$status.Text="No se pudo iniciar el movimiento: $_"}
}
function pollRecycle {
    $message=$null
    while($recycleEvents.TryDequeue([ref]$message)){
        if($message -is [Collections.IDictionary]){
            [void]$movingPaths.Remove($message.path)
            foreach($block in $map.Children){
                if($block.Tag.path -eq $message.path){paintMovingTile $block;break}
            }
        }else{
            $script:recycleCompleted=[Math]::Max($recycleCompleted,$message.Completed)
            if($message.Total){
                $script:recycleWork=[Math]::Min(1,($message.Done/$message.Total))
            }
            $status.Text="Papelera | $recycleCompleted de $($recycleSelection.Count)"
            if($message.Total -or $recycleWork){$status.Text+=" | $([int](100*$recycleWork)) % estimado por Windows"}
        }
    }
    # Windows reports work for the operation as a whole. Spread it over the tiles in
    # selection order so they switch off one after another instead of all at once.
    $total=$recycleSelection.Count
    $fraction=[Math]::Min(.99,[Math]::Max($recycleWork,$recycleCompleted/[double]$total))
    # Windows often reports nothing until the end. Keep the squares draining at a steady
    # pace (about 1.5 s per file) so the tile never sits frozen, but stop short of the end.
    $paced=[Math]::Min(($recycleClock.ElapsedMilliseconds/1500.0),$total-.1)/$total
    $fraction=[Math]::Min(.99,[Math]::Max($fraction,$paced))
    $order=@{}
    for($i=0; $i -lt $total; $i++){$order[$recycleSelection[$i].path]=$i}
    foreach($block in $map.Children){
        $path=$block.Tag.path
        if(!$movingPaths.Contains($path) -or !$order.ContainsKey($path)){continue}
        $tile=[Math]::Min(.6,[Math]::Max(0,$fraction*$total-$order[$path]))
        # A tile only finishes once its file is really gone from disk. Then it leaves the
        # map right away instead of waiting for the whole batch.
        if(!$recycleGone.ContainsKey($path) -and !(Test-Path -LiteralPath $path)){
            $recycleGone[$path]=$recycleClock.ElapsedMilliseconds
            $tile=1
        }
        if($tile -gt [double]$recycleFractions[$path]){
            $recycleFractions[$path]=$tile
            paintMovingTile $block
        }
    }
    $settled=@($recycleGone.Keys | Where-Object {$movingPaths.Contains($_) -and $recycleClock.ElapsedMilliseconds-$recycleGone[$_] -ge 380})
    if($settled.Count -and !$recycleJob.async.IsCompleted){pruneDuring $settled}
    if(!$recycleJob.async.IsCompleted){return}
    $timer.Stop()
    try{
        $result=endBackground $recycleJob
        $script:usage=$result.usage
        $script:recycleJob=$null
        if($result.paths.Count){
            $summary=if($result.paths.Count -eq 1 -and !$result.skipped){'Movido a la Papelera'}else{"Movidos a la Papelera: $($result.paths.Count) | Omitidos: $($result.skipped)"}
            $movingPaths.Clear()
            foreach($path in $result.paths){[void]$movingPaths.Add($path);$recycleFractions[$path]=1}
            if([Windows.SystemParameters]::ClientAreaAnimation){$script:recycleFinishClock=[Diagnostics.Stopwatch]::StartNew()}
            foreach($block in $map.Children){
                paintMovingTile $block
            }
            # Update the map in memory once the squares finish. No rescan needed.
            $script:pendingPrune=@{paths=@($result.paths);summary=$summary}
            $timer.Start()
            return
        }else{$status.Text="No se movieron elementos | $($result.error)"}
    }catch{$status.Text="Error al mover a la Papelera | $_"}
    finally{$script:recycleJob=$null}
    clearMovingTiles
    $open.IsEnabled=$true
    selectItem $active
    updateBulkAction
}
function reparseTag($path){
    if(!('MigaReparse' -as [type])){
        Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class MigaReparse {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct FindData {
        public uint Attributes; public uint C1, C2, A1, A2, W1, W2;
        public uint SizeHigh; public uint SizeLow; public uint Reserved0; public uint Reserved1;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 14)] public string ShortName;
    }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr FindFirstFileW(string name, out FindData data);
    [DllImport("kernel32.dll")] static extern bool FindClose(IntPtr handle);
    public static uint Tag(string path) {
        FindData data;
        IntPtr handle = FindFirstFileW(path.TrimEnd((char)92), out data);
        if (handle == new IntPtr(-1)) throw new System.ComponentModel.Win32Exception();
        FindClose(handle);
        return data.Reserved0;
    }
}
"@
    }
    return [uint32][MigaReparse]::Tag($path)
}
function validateRecyclePath($node){
    $path=[IO.Path]::GetFullPath($node.path)
    $installed=readInstalledLocations
    $owner=findInstallation $path $installed
    if(!$owner -and $node.dir){
        $prefix=$path.TrimEnd([char]92)+[char]92
        foreach($location in $installed.Keys){
            if($location.StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase)){
                $owner=$installed[$location]
                break
            }
        }
    }
    if($owner){throw "Windows registra una instalación de $owner en esta ruta."}
    $volume=[IO.Path]::GetPathRoot($path)
    if($volume.StartsWith('\\') -or ([IO.DriveInfo]::new($volume)).DriveType -ne 'Fixed'){
        throw 'La Papelera de Miga requiere una unidad local fija.'
    }
    $item=Get-Item -LiteralPath $path -Force -ErrorAction Stop
    if($item.PSIsContainer -ne $node.dir){throw 'El tipo de elemento cambió. Vuelve a analizar la carpeta.'}
    for($parent=$path; $parent; $parent=[IO.Path]::GetDirectoryName($parent)){
        if([IO.File]::GetAttributes($parent) -band [IO.FileAttributes]::ReparsePoint){
            # OneDrive and other cloud folders are reparse points too, but they hold the
            # files themselves. Only refuse real links: symbolic links and junctions.
            # Cloud tags are 0x9000?01A (IO_REPARSE_TAG_CLOUD_*); anything else is refused.
            $tag=reparseTag $parent
            if(($tag -shr 16) -ne 0x9000 -or ($tag -band 0xFFF) -ne 0x1A){
                throw 'La ruta contiene un enlace o punto de reanálisis.'
            }
        }
    }
    return $path
}
function requestRecycle($node){
    if(!(canRecycle $node)){return}
    selectItem $node
    $summary="$(fmt $node.bytes) | $($verdict.Text)"
    if($node.dir){$summary+="`nSe moverá la carpeta completa con todo su contenido."}
    if(!(confirmRecycle 'Mover a la Papelera' $summary @($node.path))){return}
    beginRecycle @($node) $false
}
$removeConfirmed.Add_Click({requestBulkRecycle})
$removeFromDetails.Add_Click({requestRecycle $active})
$previewFrame.Add_Click({if($active){openImageViewer $active.path}})
if(Test-Path -LiteralPath $decisionsFile){
    try{
        $stored=Get-Content -LiteralPath $decisionsFile -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
        foreach($entry in $stored.PSObject.Properties){$fileDecisions[$entry.Name]=[string]$entry.Value}
    }catch{}
}
$form.Add_Closing({param($sender,$eventArgs) if($recycleJob){$eventArgs.Cancel=$true}})
$form.Add_Closed({
    $timer.Stop()
    if($worker -and !$worker.HasExited){$worker.Kill()}
    if($mapJob){$mapJob.pipeline.Dispose();$mapJob.runspace.Dispose()}
})
$savedTheme=if(Test-Path -LiteralPath $themeFile){Get-Content -LiteralPath $themeFile -ErrorAction SilentlyContinue}
$systemTheme=Get-ItemPropertyValue 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' 'AppsUseLightTheme' -ErrorAction SilentlyContinue
applyTheme ($savedTheme -eq 'dark' -or (!$savedTheme -and $systemTheme -eq 0))
try{populateWelcome}catch{$status.Text="No se pudo preparar la bienvenida: $_"}
# Last line of defence: an unexpected error is logged and shown, instead of closing Miga.
$errorLog=Join-Path $env:LOCALAPPDATA 'Miga\errores.log'
$form.Dispatcher.Add_UnhandledException({
    param($sender,$eventArgs)
    $eventArgs.Handled=$true
    try{
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($errorLog))
        Add-Content -LiteralPath $errorLog -Value "[$((Get-Date).ToString('s'))] $($eventArgs.Exception)" -Encoding UTF8
    }catch{}
    $status.Text="Algo falló, pero Miga sigue abierta: $($eventArgs.Exception.GetBaseException().Message) (detalle en $errorLog)"
})
[void]$form.ShowDialog()






