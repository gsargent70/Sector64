@echo off
rem Sector64: open Commodore disk images and archives from Explorer.
rem
rem Adds Sector64 to "Open with" for .d64, .d71, .d81, .d80, .d82, .g64,
rem .nib, .nbz, .x64, .d2m, .t64, .tap, .crt, .p00, .sid, .lnx, .lbr and .wr3, and makes
rem it the app that opens each one nothing else opens yet. A type you
rem already open with something else (VICE, say) keeps that app: pick
rem Sector64 for it with "Open with" > "Choose another app".
rem
rem For this Windows user only, no administrator needed. Run it again if
rem you move the Sector64 folder. unregister-file-types.cmd undoes it.
setlocal EnableExtensions
set "EXE=%~dp0Sector64.exe"
if not exist "%EXE%" goto noexe
set "K=HKCU\Software\Classes"
set "TYPES=d64 d71 d81 d80 d82 g64 nib nbz x64 d2m t64 tap crt p00 sid lnx lbr wr3"

reg add "%K%\Sector64.File" /ve /d "Commodore disk image or archive" /f >nul || goto failed
reg add "%K%\Sector64.File\DefaultIcon" /ve /d "\"%EXE%\",0" /f >nul || goto failed
reg add "%K%\Sector64.File\shell\open\command" /ve /d "\"%EXE%\" \"%%1\"" /f >nul || goto failed
reg add "%K%\Applications\Sector64.exe" /v FriendlyAppName /d "Sector64" /f >nul || goto failed
reg add "%K%\Applications\Sector64.exe\shell\open\command" /ve /d "\"%EXE%\" \"%%1\"" /f >nul || goto failed
for %%e in (%TYPES%) do call :one %%e || goto failed

echo Sector64 now opens Commodore disk images and archives:
echo   %TYPES%
echo (types already set to another app keep it; use "Open with" for those)
exit /b 0

:one
reg add "%K%\.%1\OpenWithProgids" /v Sector64.File /t REG_NONE /f >nul || exit /b 1
reg add "%K%\Applications\Sector64.exe\SupportedTypes" /v .%1 /d "" /f >nul || exit /b 1
rem The app it opens with now: the user's own, else the machine's.
set "CUR="
for %%r in (HKCU HKLM) do if not defined CUR call :current "%%r\Software\Classes\.%1"
if not defined CUR reg add "%K%\.%1" /ve /d Sector64.File /f >nul || exit /b 1
exit /b 0

:current
for /f "tokens=2,*" %%a in ('reg query %1 /ve 2^>nul ^| find "REG_SZ"') do set "CUR=%%b"
if "%CUR%"=="(value not set)" set "CUR="
exit /b 0

:noexe
echo Sector64.exe isn't in this folder. Run this script from the Sector64 folder.
exit /b 1

:failed
echo Couldn't write the file types to the registry.
exit /b 1
