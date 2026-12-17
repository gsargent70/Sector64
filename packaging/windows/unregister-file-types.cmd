@echo off
rem Sector64: undo register-file-types.cmd. Removes Sector64 from "Open with"
rem and from the file types it opens, for this Windows user.
setlocal EnableExtensions
set "K=HKCU\Software\Classes"
set "TYPES=d64 d71 d81 d80 d82 g64 nib nbz x64 d2m t64 tap crt p00 sid lnx lbr wr3"
for %%e in (%TYPES%) do call :one %%e
reg delete "%K%\Applications\Sector64.exe" /f >nul 2>&1
reg delete "%K%\Sector64.File" /f >nul 2>&1
echo Sector64's file types are removed.
exit /b 0

:one
reg delete "%K%\.%1\OpenWithProgids" /v Sector64.File /f >nul 2>&1
set "CUR="
for /f "tokens=2,*" %%a in ('reg query "%K%\.%1" /ve 2^>nul ^| find "REG_SZ"') do set "CUR=%%b"
if "%CUR%"=="Sector64.File" reg delete "%K%\.%1" /ve /f >nul 2>&1
rem Drop the keys this left empty.
reg query "%K%\.%1\OpenWithProgids" 2>nul | find "REG_" >nul || reg delete "%K%\.%1\OpenWithProgids" /f >nul 2>&1
reg query "%K%\.%1" 2>nul | findstr /c:"REG_" /c:"\.%1\" >nul || reg delete "%K%\.%1" /f >nul 2>&1
exit /b 0
