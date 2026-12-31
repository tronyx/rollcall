@echo off
rem Runs a Rollcall command with the settings of this install, for example:
rem
rem   rollcall-cli reset-password USERNAME
rem   rollcall-cli backup
rem   rollcall-cli restore FILE
rem
rem It needs a Command Prompt or Terminal started with "Run as administrator".
rem "rollcall-cli service" lists the commands for the service itself.
if "%~1"=="" goto usage
if /i "%~1"=="service" goto service
"%~dp0rollcall.exe" service cli %*
exit /b %errorlevel%

:service
"%~dp0rollcall.exe" %*
exit /b %errorlevel%

:usage
echo Usage: rollcall-cli reset-password USERNAME, backup, restore FILE or service ... 1>&2
exit /b 2
