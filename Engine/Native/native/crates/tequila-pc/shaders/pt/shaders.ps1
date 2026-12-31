# Compiles the path tracing's shaders next to their sources, several at a time.
#   -Only paths,look   only those.
param([string]$Dxc='',[string[]]$Only=@(),[int]$Threads=8)
$ErrorActionPreference='Stop'
if(!$Dxc){$Dxc=Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\dxc.exe" -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName}
if(!$Dxc){throw 'dxc.exe was not found: install the Windows SDK, or give its path with -Dxc.'}
# file, entry, output, options
$jobs=@'
path cellsFind cellsFind
path paths paths
path skin skin
path fog fog
stages tally tally
stages tallyMore tallyMore
stages tallyNone tallyNone
stages cellsAim cellsAim
stages cellsSettle cellsSettle
stages hints hints
stages aim aim
stages shoot shoot
stages shade shade -DLIGHT_ONES
stages shadeHeavy shadeHeavy -DHEAVY
stages leafSun leafSun
stages goOn goOn -DGOING
stages settle settle
stages choose choose
stages look look
stages mix mix
stages evenFind evenFind
stages even even
trace settings settings
trace ready ready
trace grid grid
trace notes notes
trace sunTrace sunTrace
trace sunCompose sunCompose
glass glassFind glassFind
glass glassTally glassTally
glass glassTrace glassTrace
glass glassMix glassMix
glass waterFind waterFind -DWATER
glass waterTally waterTally -DWATER
glass waterTrace waterTrace -DWATER
glass waterMix waterMix -DWATER
gather begin begin
gather gbufferFull gbufferFull
gather paint paint -DPAINT
scene records records
sun sunRecords sunRecords
sun sunInputs sunInputs
night nightInputs nightInputs
materials materials materials
materials series series
materials hair hair
lamps lampsBegin lampsBegin
lamps lampsMask lampsMask
lamps lampsCopy lampsCopy
lamps sky sky
lamps skyFine skyFine
lamps clouds clouds
instead putLight putLight -DLIGHT
instead putWaves putWaves -DWAVES
instead putGleam putGleam -DGLEAM
instead putGleam putGleamB -DGLEAM -DBLUR
instead wideCone wideCone -DCONE
instead noProbes noProbes -DPROBES
instead noTiles noTiles -DTILES
instead lampsSame lampsSame -DSAME
instead lampsNone lampsNone -DLAMPS
instead lampsKnown lampsKnown -DLAMPS
instead lampsTaken lampsTaken -DLAMPS
instead fogLight fogLight -DFOG
matter matter matter
pane glassInputs glassInputs
pane noPanes noPanes -DTILES
pane glassPut glassPut -DPUT
pane waterBegin waterBegin -DWATER
pane waterInputs waterInputs -DWATER
pane waterPut waterPut -DPUT -DWATER
'@ -split "`r?`n" | Where-Object {$_} | ForEach-Object {,($_ -split ' ')}
$Only=@($Only | ForEach-Object {$_ -split ','} | Where-Object {$_})
if($Only.Count){$jobs=@($jobs | Where-Object {$Only -contains $_[2]})}
$bad=@($jobs | ForEach-Object -ThrottleLimit $Threads -Parallel {
  $j=$_; $dir=$using:PSScriptRoot
  $o=@($j | Select-Object -Skip 3)
  $said=& $using:Dxc -nologo -T cs_6_6 -E $j[1] -O3 -Ges -WX -HV 2021 @o -Fo "$dir\$($j[2]).dxil" "$dir\$($j[0]).hlsl" 2>&1
  if($LASTEXITCODE){"FAILED $($j[2])`n$(($said | Select-Object -First 12) -join "`n")"}
})
$bad
"$($jobs.Count-$bad.Count) shaders out of $($jobs.Count)"
exit $bad.Count
