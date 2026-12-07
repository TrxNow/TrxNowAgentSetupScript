$ErrorActionPreference = 'Stop'
$bookmarksPath = $env:TRX_BOOKMARKS
$defaultUrls = @(
    @{ name = 'Salesforce'; url = 'https://evolve1.my.salesforce.com/' },
    @{ name = 'NHTSA VIN Decoder'; url = 'https://vpic.nhtsa.dot.gov/decoder/' }
)

function New-BookmarkEntry($name, $url) {
    [ordered]@{ date_added = '0'; guid = [guid]::NewGuid().ToString(); id = [string](Get-Random -Minimum 1 -Maximum 2000000); name = $name; type = 'url'; url = $url }
}

function New-BookmarkFolder($id, $name) {
    @{ children = @(); date_added = '0'; date_modified = '0'; guid = [guid]::NewGuid().ToString(); id = $id; name = $name; type = 'folder' }
}

$bookmarks = $null
if (Test-Path -LiteralPath $bookmarksPath) {
    # An unreadable file stops here, so someone's existing bookmarks are never overwritten.
    $bookmarks = Get-Content -LiteralPath $bookmarksPath -Raw -Encoding UTF8 | ConvertFrom-Json
    Copy-Item -LiteralPath $bookmarksPath -Destination ($bookmarksPath + '.trxnow-backup') -Force
}
if (-not $bookmarks) {
    $bookmarks = @{ checksum = ''; roots = @{}; version = 1 }
}
if (-not $bookmarks.roots) { $bookmarks | Add-Member NoteProperty roots @{} -Force }
if (-not $bookmarks.roots.bookmark_bar) { $bookmarks.roots.bookmark_bar = New-BookmarkFolder '1' 'Bookmarks bar' }
if (-not $bookmarks.roots.other) { $bookmarks.roots.other = New-BookmarkFolder '2' 'Other bookmarks' }
if (-not $bookmarks.roots.synced) { $bookmarks.roots.synced = New-BookmarkFolder '3' 'Mobile bookmarks' }
if (-not $bookmarks.version) { $bookmarks.version = 1 }

$bar = $bookmarks.roots.bookmark_bar
if (-not $bar.children) { $bar.children = @() }
foreach ($d in $defaultUrls) {
    if (-not ($bar.children | Where-Object { $_.url -eq $d.url })) {
        $bar.children += New-BookmarkEntry $d.name $d.url
    }
}

$dir = Split-Path $bookmarksPath
if (!(Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
$bookmarks | ConvertTo-Json -Depth 100 | Set-Content -LiteralPath $bookmarksPath -Encoding UTF8
