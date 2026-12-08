@echo off
REM ============================================================================
REM Exelyn Agent Installer for Windows (CMD wrapper)
REM ============================================================================
REM This batch file launches the PowerShell installer for users running CMD.
REM
REM Usage:
REM   curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/scripts/install.cmd -o install.cmd && install.cmd && del install.cmd
REM
REM Or if you're already in PowerShell, use the direct command instead:
REM   iex (irm https://exelyn404.github.io/exelyn-ai-agent/install.ps1)
REM ============================================================================

echo.
echo  Exelyn Agent Installer
echo  Launching PowerShell installer...
echo.

powershell -ExecutionPolicy ByPass -NoProfile -Command "iex (irm https://exelyn404.github.io/exelyn-ai-agent/install.ps1)"

if %ERRORLEVEL% NEQ 0 (
    echo.
    echo  Installation failed. Please try running PowerShell directly:
    echo    powershell -ExecutionPolicy ByPass -c "iex (irm https://exelyn404.github.io/exelyn-ai-agent/install.ps1)"
    echo.
    pause
    exit /b 1
)
