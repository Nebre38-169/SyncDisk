# Génère (ou régénère) les dossiers de test de file_sync.
#
#   test_disk/     joue le rôle du disque externe (.filesync, .syncignore, dossiers)
#   test_machine/  joue le rôle des dossiers locaux de la machine
#
# Dossiers synchronisés (dans l'ordre du .filesync) :
#   Projets    cas de dates et de .syncignore (quelques fichiers)
#   Photos     beaucoup de gros fichiers seulement sur le disque -> pull long, barre visible
#   Musique    moitié plus récente sur le disque (pull), moitié seulement sur la machine (push)
#   Archives   tout est identique -> "No update", aucune barre ne doit apparaître
#   Documents  un fichier de destination en lecture seule -> échec de copie pendant un pull
#
# Usage (depuis le dossier file_sync) :
#   .\make_test_dirs.ps1                         -> .filesync AVEC BOM
#   .\make_test_dirs.ps1 -NoBom                  -> .filesync sans BOM
#   .\make_test_dirs.ps1 -FileCount 500 -FileSizeKB 4096   -> plus de matière
#
# Puis : cargo run -- pull test_disk
#
# Si PowerShell refuse d'exécuter le script :
#   powershell -ExecutionPolicy Bypass -File .\make_test_dirs.ps1

param(
    [switch]$NoBom,
    # Nombre de fichiers dans Photos (Musique en reçoit la moitié de chaque côté)
    [int]$FileCount = 200,
    # Taille de chaque fichier de Photos et Musique, en Ko
    [int]$FileSizeKB = 1024
)

$ErrorActionPreference = 'Stop'
$here    = $PSScriptRoot
$disk    = Join-Path $here 'test_disk'
$machine = Join-Path $here 'test_machine'

# Repartir de zéro (-Force supprime aussi les fichiers en lecture seule)
foreach ($dir in $disk, $machine) {
    if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
}

# Date de référence fixe : les écarts entre fichiers sont toujours identiques
$base = Get-Date '2026-01-01 10:00:00'

function New-TestFile([string]$path, [string]$content, [datetime]$modified) {
    New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
    [System.IO.File]::WriteAllText($path, $content)   # UTF-8 sans BOM
    (Get-Item $path).LastWriteTime = $modified
}

# Le contenu n'a pas d'importance, seule la taille compte : un tampon réutilisé
$bigBuffer = New-Object byte[] ($FileSizeKB * 1024)
function New-BigFile([string]$path, [datetime]$modified) {
    New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
    [System.IO.File]::WriteAllBytes($path, $bigBuffer)
    (Get-Item $path).LastWriteTime = $modified
}

# --- Configuration du "disque" ---------------------------------------------
New-Item -ItemType Directory -Force $disk | Out-Null
$machineName = $env:COMPUTERNAME.ToLower()
$filesync = @"
# Fichier de test genere par make_test_dirs.ps1
$machineName -> Projets -> $machine\Projets
$machineName -> Photos -> $machine\Photos
$machineName -> Musique -> $machine\Musique
$machineName -> Archives -> $machine\Archives
$machineName -> Documents -> $machine\Documents
AUTRE-PC -> Projets -> C:\NeDoitPasApparaitre
"@
$utf8 = New-Object System.Text.UTF8Encoding (-not $NoBom)   # $true = avec BOM
[System.IO.File]::WriteAllText((Join-Path $disk '.filesync'), $filesync, $utf8)

$syncignore = @"
*.blend1
Thumbs.db
/ignore_racine/
"@
[System.IO.File]::WriteAllText((Join-Path $disk '.syncignore'), $syncignore)

# --- Projets : scénarios de dates et d'ignore ------------------------------
# Chemins relatifs à Projets/ ; $null = le fichier n'existe pas de ce côté.
# Les dates sont des décalages en minutes par rapport à $base.
$scenarios = @(
    # fichier                                   disque  machine   pull attendu         push attendu
    @{ f = 'identique.txt';                     d = 0;    m = 0    }  # rien               rien
    @{ f = 'tolerance_30s.txt';                 d = 0.5;  m = 0    }  # rien (< 1 min)     rien
    @{ f = 'disque_plus_recent.txt';            d = 120;  m = 0    }  # copier             sauter + avert.
    @{ f = 'machine_plus_recente.txt';          d = 0;    m = 120  }  # sauter + avert.    copier
    @{ f = 'seulement_disque.txt';              d = 0;    m = $null }  # copier             rien
    @{ f = 'seulement_machine.txt';             d = $null; m = 0   }  # rien               copier
    @{ f = 'sous_dossier/profond/nouveau.txt';  d = 0;    m = $null }  # copier + créer dossiers
    @{ f = 'Avec espaces et accents é.txt';     d = 60;   m = 0    }  # copier             sauter + avert.
    @{ f = 'scene.blend1';                      d = 0;    m = $null }  # ignoré (*.blend1)
    @{ f = 'Thumbs.db';                         d = 0;    m = $null }  # ignoré
    @{ f = 'ignore_racine/fichier.txt';         d = 0;    m = $null }  # ignoré (/ignore_racine/)
    @{ f = 'garde/ignore_racine/fichier.txt';   d = 0;    m = $null }  # PAS ignoré (motif ancré)
)

foreach ($s in $scenarios) {
    if ($null -ne $s.d) {
        New-TestFile (Join-Path $disk "Projets/$($s.f)") "version DISQUE de $($s.f)" $base.AddMinutes($s.d)
    }
    if ($null -ne $s.m) {
        New-TestFile (Join-Path $machine "Projets/$($s.f)") "version MACHINE de $($s.f)" $base.AddMinutes($s.m)
    }
}

# --- Photos : beaucoup de gros fichiers, seulement sur le disque -----------
# pull : $FileCount créations, réparties dans des sous-dossiers par mois
# push : rien (le dossier machine n'existe même pas au départ)
for ($i = 1; $i -le $FileCount; $i++) {
    $month = '{0:D2}' -f (($i % 12) + 1)
    New-BigFile (Join-Path $disk ("Photos/2025-$month/IMG_{0:D4}.jpg" -f $i)) $base
}

# --- Musique : des mises à jour dans chaque sens ---------------------------
# piste_A_* : présentes des deux côtés, plus récentes sur le disque -> pull = mises à jour
# piste_B_* : seulement sur la machine                              -> push = créations
$half = [Math]::Max(1, [int]($FileCount / 2))
for ($i = 1; $i -le $half; $i++) {
    $name = 'piste_A_{0:D3}.mp3' -f $i
    New-BigFile (Join-Path $disk "Musique/$name") $base.AddMinutes(30)
    New-BigFile (Join-Path $machine "Musique/$name") $base
    New-BigFile (Join-Path $machine ('Musique/piste_B_{0:D3}.mp3' -f $i)) $base
}

# --- Archives : tout est identique -> "No update" dans les deux sens -------
for ($i = 1; $i -le 20; $i++) {
    $name = 'Archives/backup_{0:D2}.zip' -f $i
    New-TestFile (Join-Path $disk $name) "archive $i" $base
    New-TestFile (Join-Path $machine $name) "archive $i" $base
}

# --- Documents : une copie qui échoue pendant un pull -----------------------
# Les fichiers sont plus récents sur le disque, donc pull veut tous les copier.
# verrouille.txt est en lecture seule sur la machine : son écrasement échoue.
for ($i = 1; $i -le 10; $i++) {
    $name = 'Documents/note_{0:D2}.txt' -f $i
    New-TestFile (Join-Path $disk $name) "note $i (disque)" $base.AddMinutes(10)
    New-TestFile (Join-Path $machine $name) "note $i (machine)" $base
}
New-TestFile (Join-Path $disk 'Documents/verrouille.txt') 'verrouille (disque)' $base.AddMinutes(10)
$locked = Join-Path $machine 'Documents/verrouille.txt'
New-TestFile $locked 'verrouille (machine)' $base
(Get-Item $locked).IsReadOnly = $true

# --- Résumé ----------------------------------------------------------------
$bomText = if ($NoBom) { 'sans BOM' } else { 'AVEC BOM' }
$photosMB = [Math]::Round($FileCount * $FileSizeKB / 1024)
Write-Host "Dossiers de test generes ($bomText) :"
Write-Host "  disque  : $disk"
Write-Host "  machine : $machine"
Write-Host ""
Write-Host "Attendu pour 'pull' :"
Write-Host "  Projets   : 5 a copier, 1 avertissement"
Write-Host "  Photos    : $FileCount a creer (~$photosMB Mo)"
Write-Host "  Musique   : $half a mettre a jour"
Write-Host "  Archives  : No update (pas de barre)"
Write-Host "  Documents : 11 a mettre a jour, dont 1 echec (verrouille.txt)"
Write-Host "Attendu pour 'push' :"
Write-Host "  Projets   : 2 a copier, 2 avertissements"
Write-Host "  Photos    : rien (dossier absent cote machine)"
Write-Host "  Musique   : $half a creer, $half avertissements"
Write-Host "  Archives  : No update"
Write-Host "  Documents : 11 avertissements, rien a copier"
