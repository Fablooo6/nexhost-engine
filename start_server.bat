@echo off
cd /d "%~dp0"
echo Starting NexHost Engine Server...
echo Listening on 0.0.0.0:25565
echo.
cargo run
