@echo off
REM ===========================================================================
REM  run.cmd  -  double-click to play the current Stars Above build (Spike 0).
REM
REM  What it does: builds the macroquad version in "play" mode (optimised, quick
REM  to rebuild) and starts it. The FIRST build takes about 30 seconds; after a
REM  code change it rebuilds in about a second. bench.cmd reruns the physics
REM  comparison. Tab in the game opens the physics lab.
REM  Extra options are passed to the game, e.g.:  run.cmd --scenario wrap-seam
REM  Your world saves itself when you close the game and comes back next time
REM  (run.cmd --new starts a fresh world; F5 > World: Save now, Load, New world).
REM
REM  Why the long path to cargo: Rust is installed for your user only and was
REM  deliberately NOT added to PATH (notes: T-0008). Settings you change in the
REM  game are saved to settings.ron in this folder.
REM ===========================================================================
setlocal
pushd "%~dp0"
set "CARGO=%USERPROFILE%\.cargo\bin\cargo.exe"
if not exist "%CARGO%" (
  echo Rust isn't installed for this user. Install it from https://rustup.rs (the default options are fine^), then run this again.
  pause
  exit /b 1
)
echo Starting Stars Above (macroquad; building first if anything changed)...
"%CARGO%" run --profile play -q -p mq_client -- %*
if errorlevel 1 (
  echo.
  echo Something went wrong. Tell an agent, or copy the messages above to them.
  pause
)
popd
