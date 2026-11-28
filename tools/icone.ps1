# Genere l'icone de MigHelper : "MH" en ASCII (police FIGlet Fender) sur fond noir.
# Usage : icone.ps1 <dossier de sortie>  -> mighelper.ico + apercus PNG
param([string]$Sortie)
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Sortie | Out-Null

# Couleurs du theme de l'application
$BG     = [Drawing.Color]::FromArgb(255, 0x0C, 0x0C, 0x0E)
$BRIGHT = [Drawing.Color]::FromArgb(255, 0xF4, 0xF4, 0xF5)
$LINE   = [Drawing.Color]::FromArgb(255, 0x52, 0x52, 0x5E)
$ACCENT = [Drawing.Color]::FromArgb(255, 0x7A, 0xA2, 0xF7)

$art = @(
  '''||\   /||` ''||  ||`',
  ' ||\\.//||   ||  || ',
  ' ||     ||   ||''''|| ',
  ' ||     ||   ||  || ',
  '.||     ||. .||  ||.'
)

function Nouveau([int]$n) {
  $b = New-Object Drawing.Bitmap $n, $n, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [Drawing.Graphics]::FromImage($b)
  $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'; $g.Clear([Drawing.Color]::Transparent)
  # fond noir aux coins legerement arrondis
  $r = [Math]::Max(2, [int]($n * 0.14)); $p = New-Object Drawing.Drawing2D.GraphicsPath
  $p.AddArc(0, 0, 2*$r, 2*$r, 180, 90); $p.AddArc($n-2*$r-1, 0, 2*$r, 2*$r, 270, 90)
  $p.AddArc($n-2*$r-1, $n-2*$r-1, 2*$r, 2*$r, 0, 90); $p.AddArc(0, $n-2*$r-1, 2*$r, 2*$r, 90, 90); $p.CloseFigure()
  $g.FillPath((New-Object Drawing.SolidBrush $BG), $p)
  return @($b, $g)
}

# Texte monospace pose cellule par cellule (alignement exact, comme dans l'application)
function Grille($g, [string[]]$lignes, [string]$police, [float]$taille, [Drawing.FontStyle]$style, $couleur, [float]$x0, [float]$y0, [float]$cw, [float]$ch) {
  $f = New-Object Drawing.Font $police, $taille, $style, ([Drawing.GraphicsUnit]::Pixel)
  $br = New-Object Drawing.SolidBrush $couleur
  $sf = [Drawing.StringFormat]::GenericTypographic
  for ($i = 0; $i -lt $lignes.Count; $i++) {
    $l = $lignes[$i]
    for ($j = 0; $j -lt $l.Length; $j++) {
      if ($l[$j] -ne ' ') { $g.DrawString([string]$l[$j], $f, $br, $x0 + $j * $cw, $y0 + $i * $ch, $sf) }
    }
  }
}

function Grande([int]$n) {
  $b, $g = Nouveau $n
  # cellule : largeur = 0.55 x taille de police (Consolas)
  $cols = 20; $marge = $n * 0.10
  $cw = ($n - 2 * $marge) / $cols; $taille = $cw / 0.55; $ch = $taille * 1.05
  $hArt = 5 * $ch
  $y0 = ($n - $hArt) / 2 - $n * 0.04
  Grille $g $art 'Consolas' $taille ([Drawing.FontStyle]::Bold) $BRIGHT $marge $y0 $cw $ch
  # coins de cadre et curseur, facon terminal
  $c = 1.6 * $cw; $t = [Math]::Max(1.0, $n / 128.0)
  $pen = New-Object Drawing.Pen $LINE, $t
  $m = $n * 0.07
  $g.DrawLines($pen, [Drawing.PointF[]]@((New-Object Drawing.PointF $m, ($m + $c)), (New-Object Drawing.PointF $m, $m), (New-Object Drawing.PointF ($m + $c), $m)))
  $g.DrawLines($pen, [Drawing.PointF[]]@((New-Object Drawing.PointF ($n - $m - $c), $m), (New-Object Drawing.PointF ($n - $m), $m), (New-Object Drawing.PointF ($n - $m), ($m + $c))))
  $g.DrawLines($pen, [Drawing.PointF[]]@((New-Object Drawing.PointF $m, ($n - $m - $c)), (New-Object Drawing.PointF $m, ($n - $m)), (New-Object Drawing.PointF ($m + $c), ($n - $m))))
  $g.DrawLines($pen, [Drawing.PointF[]]@((New-Object Drawing.PointF ($n - $m - $c), ($n - $m)), (New-Object Drawing.PointF ($n - $m), ($n - $m)), (New-Object Drawing.PointF ($n - $m), ($n - $m - $c))))
  # invite "> _" sous le texte
  $yp = $y0 + $hArt + $ch * 0.6
  Grille $g @('>_') 'Consolas' $taille ([Drawing.FontStyle]::Bold) $ACCENT $marge ($yp) $cw $ch
  $g.Dispose(); return $b
}

function Petite([int]$n) {
  $b, $g = Nouveau $n
  # "MH" en Consolas gras, plein cadre, + soulignement accent (curseur)
  $sf = [Drawing.StringFormat]::GenericTypographic
  # plus grande police dont "MH" tient dans 80 % de la largeur
  $taille = $n * 0.70
  do {
    $f = New-Object Drawing.Font 'Consolas', $taille, ([Drawing.FontStyle]::Bold), ([Drawing.GraphicsUnit]::Pixel)
    $sz = $g.MeasureString('MH', $f, 1000, $sf)
    $taille -= 0.5
  } while ($sz.Width -gt $n * 0.80 -and $taille -gt 4)
  $x = ($n - $sz.Width) / 2; $y = ($n - $sz.Height) / 2 - $n * 0.06
  $g.TextRenderingHint = 'AntiAlias'
  $g.DrawString('MH', $f, (New-Object Drawing.SolidBrush $BRIGHT), $x, $y, $sf)
  $h = [Math]::Max(1, [int]($n / 12)); $yb = [int]($n * 0.80)
  $g.FillRectangle((New-Object Drawing.SolidBrush $ACCENT), [int]($n * 0.22), $yb, [int]($n * 0.56), $h)
  $g.Dispose(); return $b
}

$tailles = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$pngs = @()
foreach ($n in $tailles) {
  $b = if ($n -ge 96) { Grande $n } else { Petite $n }
  $ms = New-Object IO.MemoryStream
  $b.Save($ms, [Drawing.Imaging.ImageFormat]::Png)
  if ($n -in 16, 32, 64, 96, 256) { $b.Save((Join-Path $Sortie "apercu_$n.png"), [Drawing.Imaging.ImageFormat]::Png) }
  $pngs += ,@($n, $ms.ToArray()); $b.Dispose()
}

# Conteneur ICO (entrees PNG, Windows Vista et suivants)
$out = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter $out
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
$offset = 6 + 16 * $pngs.Count
foreach ($p in $pngs) {
  $n = $p[0]; $data = $p[1]
  $w.Write([byte]($(if ($n -ge 256) { 0 } else { $n }))); $w.Write([byte]($(if ($n -ge 256) { 0 } else { $n })))
  $w.Write([byte]0); $w.Write([byte]0); $w.Write([uint16]1); $w.Write([uint16]32)
  $w.Write([uint32]$data.Length); $w.Write([uint32]$offset); $offset += $data.Length
}
foreach ($p in $pngs) { $w.Write($p[1]) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $Sortie 'mighelper.ico'), $out.ToArray())
"ok : $($pngs.Count) tailles"
