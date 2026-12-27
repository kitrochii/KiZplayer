@echo off
setlocal
title KiZPlayer NEO - DirectX 12
ver
echo Architecture: %PROCESSOR_ARCHITECTURE% %PROCESSOR_ARCHITEW6432%
if not exist "%~dp0KiZPlayer-NEO.exe" (
  echo KiZPlayer-NEO.exe is missing. Extract the entire ZIP to a new folder.
  pause
  exit /b 1
)
echo Starting KiZPlayer NEO with DirectX 12. Exit via the tray to close this window.
start "" /wait "%~dp0KiZPlayer-NEO.exe" --dx12
set "result=%errorlevel%"
if "%result%"=="0" exit /b 0
echo KiZPlayer NEO exit code: %result%
echo Log: "%LOCALAPPDATA%\KiZplayer\startup.log"
if exist "%LOCALAPPDATA%\KiZplayer\startup.log" type "%LOCALAPPDATA%\KiZplayer\startup.log"
pause
exit /b %result%
