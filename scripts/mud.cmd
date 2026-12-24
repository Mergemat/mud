@echo off
setlocal
set "MUD_ROOT=%~dp0.."
if not defined BLOOD_BIN set "BLOOD_BIN=%MUD_ROOT%\toolchain\bin\blood.exe"
if not defined MUD_CACHE_DIR set "MUD_CACHE_DIR=%LOCALAPPDATA%\MUD\cache"
"%MUD_ROOT%\libexec\mud.exe" %*
exit /b %ERRORLEVEL%
