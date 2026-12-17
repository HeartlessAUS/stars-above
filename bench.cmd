@echo off
REM ===========================================================================
REM  bench.cmd  -  runs the physics comparison (Avian vs Rapier), ~5-10 minutes.
REM  Results: bench\results\physbench-<date>.tsv  (an agent turns them into a note)
REM  Runs everything with 1 CPU thread, then 4 (a mid-range PC's worth). Each in
REM  its own process because Bevy's thread pools are set once per process.
REM ===========================================================================
setlocal
pushd "%~dp0"
set "CARGO=%USERPROFILE%\.cargo\bin\cargo.exe"
if not exist bench\results mkdir bench\results
REM The date comes from PowerShell as yyyy-MM-dd: %DATE% looks different on every PC's regional settings.
for /f %%D in ('powershell -NoProfile -Command "Get-Date -Format yyyy-MM-dd"') do set "TODAY=%%D"
set "OUT=bench\results\physbench-%TODAY%.tsv"
"%CARGO%" build --release -q -p physbench || goto :fail
for %%T in (1 4) do target\release\physbench.exe --threads %%T --out "%OUT%" || goto :fail
echo.
echo Done. Results in %OUT%
pause
popd
exit /b 0
:fail
echo Something went wrong. Tell an agent, or copy the messages above to them.
pause
popd
exit /b 1
