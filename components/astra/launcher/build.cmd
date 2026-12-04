@echo off
setlocal
set "root=%~dp0"
set "compiler=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if not exist "%compiler%" (
  echo The Windows .NET Framework compiler is required.
  exit /b 1
)
"%compiler%" /nologo /target:winexe /optimize+ /reference:System.Windows.Forms.dll "/win32icon:%root%web\assets\icons\brand\astra.ico" "/out:%root%AstraAgent.exe" "%root%native\Launcher.cs"
if errorlevel 1 exit /b 1
"%compiler%" /nologo /target:exe /define:CLI /optimize+ /reference:System.Windows.Forms.dll "/win32icon:%root%web\assets\icons\brand\astra.ico" "/out:%root%AstraAgent.CLI.exe" "%root%native\Launcher.cs"
exit /b %errorlevel%
