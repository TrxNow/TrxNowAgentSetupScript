# TrxNow Agent PC Setup

A small Windows app that sets up a new TrxNow agent PC. Plug in the USB drive, run one program, tick the steps you want, and the app installs the software, applies the company settings and checks that the PC is ready to hand over.

Written in Rust with no runtime dependencies (a single `.exe`), code signed, and able to update itself from this repository's GitHub releases.

## What it sets up

The full install runs the ticked items in this order:

| Step | What it does |
| --- | --- |
| Rename PC | Renames the PC (Windows name rules are checked), forces a restart, and resumes the install after you sign back in |
| Chrome + bookmarks | Installs Chrome and merges the default bookmarks for every user profile on the PC |
| ClassroomSpy Pro | Installs ClassroomSpy Pro, then starts it and confirms it is running (the agent service, the Console, or both) |
| CSS account | Creates the local `CSS` account if it does not exist yet |
| Syncro | Installs .NET Framework 4.8 first if the PC has nothing as new as 4.6.2, then installs the Syncro agent |
| Salesforce shortcut | Puts the "Login - Salesforce" shortcut on the Public Desktop, so every user gets it |
| Wallpaper/lock | Sets the desktop wallpaper and lock screen, and applies the wallpaper to other users at their next sign-in |
| Time zone (EST) | Sets the time zone to Eastern Standard Time |
| USB unlock tray icon | Adds the unlock tray icon on PCs where the USB block was run; skips other PCs |
| Account password | Adds a password to the signed-in account if it has none. An existing password is never changed. Unticked by default |

Software that is already installed is detected and skipped. Before anything runs, the app checks for problems (not running as administrator, missing installer files). Every step ends in a pass/fail checklist, and **Retry Failed** re-runs only the steps that failed.

.NET Framework is downloaded from Microsoft when it is needed. For PCs without internet, put Microsoft's offline installer `ndp48-x86-x64-allos-enu.exe` in `Agent PC Setup Files`.

**Final Check** looks at the PC without changing anything and reports whether it is ready to hand over: PC name, Chrome, ClassroomSpy Pro, Syncro, CSS account, Salesforce shortcut, lock screen and time zone.

## Using it

1. Copy the repository contents to a USB drive, keeping `START HERE - TrxNow Setup.exe` next to the `Agent PC Setup Files` folder.
2. 2. On the new PC, run `START HERE - TrxNow Setup.exe` as administrator.
   3. 3. Tick the menu items you want and start the full install. If the PC needs renaming, that question comes first.
      4. 4. After the forced restart, sign back in. The install resumes automatically with the same ticked items.
         5. 5. Run **Final Check** and fix anything marked `[ !! ]`.
           
            6. ### Wallpaper
           
            7. By default the wallpaper depends on location: the TrxNow wallpaper in the US and the DAA wallpaper in Canada. Location comes from the PC's internet address, falling back to the Windows region setting. If neither can be read, the TrxNow wallpaper is used. A technician can cycle the choice between Auto, TrxNow and DAA in the app.
           
            8. The lock screen is read back after it is set and must show the same image as the desktop.
           
            9. ### Command-line options
           
            10. | Option | Effect |
            11. | --- | --- |
            12. | `--preview` | Logs what would happen without changing anything on the PC |
            13. | `--wallpaper=Auto`, `--wallpaper=TrxNow` or `--wallpaper=DAA` | Forces the wallpaper choice |
            14. | `--resume-full --ticks=<mask>` | Used internally to resume the full install after the restart |
           
            15. ## Updates
           
            16. On start the app checks the latest GitHub release of this repository and shows when a newer version is available. An update is downloaded, verified to be a program signed with the same certificate as the running copy, and then swapped in and restarted. Unsigned or differently signed downloads are rejected.
           
            17. If the repository is ever made private, put a GitHub token in `update-token.txt` next to the program.
           
            18. ## Repository layout
           
            19. | Path | Contents |
            20. | --- | --- |
            21. | `START HERE - TrxNow Setup.exe` | The built, signed app that technicians run |
            22. | `Agent PC Setup Files/` | Installers and assets the app uses: Chrome, ClassroomSpy Pro, Syncro, the Salesforce shortcut and the TrxNow wallpaper |
            23. | `Agent PC Setup Files/TrxNowSetupUI/` | Rust source: `src/main.rs`, `src/actions.rs` (setup steps, update and final check), `src/ui.rs` (window), and the embedded PowerShell scripts |
            24. | `Agent PC Setup Files/TrxNowSetupUI/build.ps1` | Local build, sign and publish script |
            25. | `.github/workflows/release.yml` | Tests every change and publishes releases |
           
            26. ## Building
           
            27. You need Windows, the Rust toolchain, the C++ build tools and the Windows SDK (for `signtool.exe`). From `Agent PC Setup Files/TrxNowSetupUI`:
           
            28. ```powershell
                .\build.ps1
                ```

                This builds, signs with a code-signing certificate that has "Trx" in its name, and copies the result to `START HERE - TrxNow Setup.exe` at the repository root.

                | Option | Effect |
                | --- | --- |
                | `-Thumbprint <thumbprint>` | Sign with a specific certificate |
                | `-NoSign` | Build without signing |
                | `-Publish` | Also publish the build as a GitHub release (needs the `gh` CLI) |

                ## Running the tests

                ```powershell
                $env:TRX_TEST_BUILD = "1"
                cargo test --release
                ```

                `TRX_TEST_BUILD` stops the test program from asking for administrator rights. The tests need Windows because they use PowerShell and the registry.

                ## Releasing a new version

                1. Change `version` in `Cargo.toml` (the app reads its version from there).
                2. 2. Update `LAST_UPDATED` and the version history in the header of `src/main.rs`.
                   3. 3. Push to `main`.
                     
                      4. The `Test and release` workflow runs the tests, and if they pass and that version has not been released yet, it builds, signs and publishes a release. Add the repository secrets `CODESIGN_PFX_BASE64` and `CODESIGN_PFX_PASSWORD` so releases are signed. Without them the release is unsigned, and signed copies of the app will refuse to update to it.
                     
                      5. ## Credits
                     
                      6. Developed by Gavin Norwood.
                      7. 
