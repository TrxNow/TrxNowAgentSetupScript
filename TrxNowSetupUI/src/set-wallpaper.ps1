# Written to C:\ProgramData\TrxNow by the setup app and run at each user's sign-in.
$stamp = '__STAMP__'
$key = 'HKCU:\Software\TrxNow'
if ((Get-ItemProperty -Path $key -ErrorAction SilentlyContinue).Wallpaper -eq $stamp) { exit }
Start-Sleep -Seconds 5
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class Wallpaper { [DllImport("user32.dll", CharSet=CharSet.Auto)] public static extern int SystemParametersInfo(int uAction, int uParam, string lpvParam, int fuWinIni); }'
if ([Wallpaper]::SystemParametersInfo(0x0014, 0, '__IMAGE__', 3) -ne 0) {
    if (!(Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
    Set-ItemProperty -Path $key -Name Wallpaper -Value $stamp
}
