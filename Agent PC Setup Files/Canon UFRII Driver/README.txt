Canon UFRII driver for "10. Reset Canon UFRII Printers/Drivers"

Download the Canon UFRII / UFR II driver for Windows from Canon, run the
download and let it extract (or unzip it), then copy the extracted folders
into THIS folder. The setup app looks through this folder (and every folder
inside it) for the Canon .inf driver files.

Example result:
  Canon UFRII Driver\x64\Driver\CNLB0MA64.INF

The reset checks for these files first. If none are found, nothing is removed.
The list of printers that were removed is saved on the PC in
C:\ProgramData\TrxNow\canon-printers-<number>.json
