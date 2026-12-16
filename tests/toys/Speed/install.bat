@echo off
copy "%~dp0speed.txt" "%GAME_DIR%\speed.txt"
echo -Dzg.mod.speed=fast >> zombieguard.args
