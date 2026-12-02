param([Parameter(Mandatory)][string]$Exe)
# Controle de compatibilite Windows 7 (CI) : liste les fonctions importees par l'exe et echoue si
# l'une d'elles n'existe pas sous Windows 7 (l'exe refuserait alors de demarrer).
$ErrorActionPreference = 'Stop'
$b = [IO.File]::ReadAllBytes((Resolve-Path $Exe))
function U16($o) { [BitConverter]::ToUInt16($b, $o) }
function U32($o) { [BitConverter]::ToUInt32($b, $o) }
function U64($o) { [BitConverter]::ToUInt64($b, $o) }
$pe = U32 0x3C
$nsec = U16 ($pe + 6)
$optSize = U16 ($pe + 20)
$opt = $pe + 24
$impRva = U32 ($opt + 120)
$secs = @()
for ($i = 0; $i -lt $nsec; $i++) {
  $s = $opt + $optSize + 40 * $i
  $secs += [pscustomobject]@{ VA = (U32 ($s + 12)); VS = (U32 ($s + 8)); Raw = (U32 ($s + 20)); RS = (U32 ($s + 16)) }
}
function Off($rva) { foreach ($s in $secs) { if ($rva -ge $s.VA -and $rva -lt $s.VA + [Math]::Max($s.VS, $s.RS)) { return [int]($rva - $s.VA + $s.Raw) } } throw "rva $rva" }
function Str($o) { $e = $o; while ($b[$e] -ne 0) { $e++ }; [Text.Encoding]::ASCII.GetString($b, $o, $e - $o) }
$imports = @()
$d = Off $impRva
while ($true) {
  $ilt = U32 $d; $nameRva = U32 ($d + 12); $iat = U32 ($d + 16)
  if ($nameRva -eq 0) { break }
  $dll = (Str (Off $nameRva)).ToLower()
  $t = Off ($(if ($ilt) { $ilt } else { $iat }))
  while ($true) {
    $v = U64 $t
    if ($v -eq 0) { break }
    if ($v -band 0x8000000000000000) { $imports += "$dll!#$($v -band 0xFFFF)" } else { $imports += "$dll!" + (Str ((Off ([uint32]$v)) + 2)) }
    $t += 8
  }
  $d += 20
}
Write-Host "$($imports.Count) fonctions importees"

# DLL et fonctions apparues apres Windows 7 (deja rencontrees ou probables).
$dllInterdites = '^(combase\.dll|bcryptprimitives\.dll|api-ms-win-core-synch-l1-2-0\.dll|shcore\.dll|api-ms-win-.*)$'
$fonctionsInterdites = @('GetSystemTimePreciseAsFileTime', 'WaitOnAddress', 'WakeByAddressAll', 'WakeByAddressSingle',
  'ProcessPrng', 'GetDpiForSystem', 'GetDpiForWindow', 'GetDpiForMonitor', 'SetProcessDpiAwarenessContext',
  'AdjustWindowRectExForDpi', 'GetSystemMetricsForDpi', 'CreateFile2', 'GetCurrentThreadStackLimits', 'SetThreadDescription')
$ko = $imports | Where-Object { $p = $_.Split('!'); $p[0] -match $dllInterdites -or $fonctionsInterdites -contains $p[1] }
if ($ko) {
  Write-Host "::error::Imports absents de Windows 7 : $($ko -join ', ')"
  exit 1
}
Write-Host "OK : aucun import posterieur a Windows 7"
