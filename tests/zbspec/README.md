# Offline ZBSpec integration

Run `tests/zbspec/run-smoke.sh` after the licensed agent build. It starts a temporary single-player session, activates a local Lua mod, checks the game and ZombieBuddy APIs, and requires exactly three successful test groups with no failures or skips.

The fixture uses the synchronous runner, hooks and assertions from [ZBSpec](https://github.com/zed-0xff/ZBSpec/blob/28aa9deb43ac98acbf9eb1c9ddd957cbb79f5888/lua/zbspec.lua) under its [MIT license](LICENSE-ZBSpec.txt). The test runs inside the game without its HTTP driver, Java plugin, server callbacks or remote commands. It does not cover maps, world loading or multiplayer.
