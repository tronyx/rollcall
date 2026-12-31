@echo off
rem Runs a Rollcall command with the settings of this install, for example:
rem
rem   rollcall-cli reset-password USERNAME
rem   rollcall-cli backup
rem   rollcall-cli restore FILE
rem
rem It needs a Command Prompt or Terminal started with "Run as administrator".
rem "rollcall-cli service" lists the commands for the service itself.
setlocal
if "%~1"=="" goto usage
if /i "%~1"=="service" goto run
set "ROLLCALL_SETTINGS=%ProgramData%\Rollcall\rollcall.env"
"%SystemRoot%\System32\fltmc.exe" >nul 2>&1
if errorlevel 1 (
  echo Only an administrator can do this. Start this window with "Run as administrator". 1>&2
  exit /b 1
)
if not exist "%ROLLCALL_SETTINGS%" (
  echo There is no %ROLLCALL_SETTINGS%. Is Rollcall installed? 1>&2
  exit /b 1
)
:run
"%~dp0rollcall.exe" %*
exit /b %errorlevel%

:usage
echo Usage: rollcall-cli reset-password USERNAME, backup, restore FILE or service ... 1>&2
exit /b 2
