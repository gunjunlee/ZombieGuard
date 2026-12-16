#!/bin/bash
set -e
mkdir -p mods/ToyCamera/42
cp mod.info mods/ToyCamera/42/mod.info
mkdir -p "$GAME_DIR/media"
cp "$MOD_DIR/camera.txt" "$GAME_DIR/media/camera.txt"
echo -Dzg.mod.camera=enabled >> zombieguard.args
