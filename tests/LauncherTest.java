import java.io.IOException; import java.nio.file.*; import java.util.*; import javax.swing.*;
import javax.swing.plaf.basic.BasicHTML;

/** Standalone headless checks for launcher folder filtering and label rendering. */
public final class LauncherTest {
    static { System.setProperty("java.awt.headless", "true"); Locale.setDefault(Locale.ENGLISH); }
    static void check(boolean ok, String m) { if (!ok) throw new AssertionError(m); }
    static void equal(Object a, Object b, String m) { if (!Objects.equals(a, b)) throw new AssertionError(m + ": " + a + " != " + b); }
    static void deleteTree(Path root) throws Exception {
        if (!Files.exists(root, LinkOption.NOFOLLOW_LINKS)) return;
        try (var paths = Files.walk(root)) { for (Path p : paths.sorted(Comparator.reverseOrder()).toList()) Files.deleteIfExists(p); }
    }
    static void testInstalled() throws Exception {
        Path root = Files.createTempDirectory("launcher-test-");
        try {
            Path w = root.resolve("workshop/content/108600");
            for (String d : new String[] {"1/mods/alpha", "2/mods/Beta", "3/mods/ZombieBuddy", "4/mods/ZombieBuddyExtra",
                    "5/mods/Nested/TooDeep", "6/other/Outside", "7/mods"}) Files.createDirectories(w.resolve(d));
            Files.writeString(w.resolve("7/mods/NotAFolder"), "file");
            List<Path> expected = List.of(w.resolve("1/mods/alpha"), w.resolve("2/mods/Beta"),
                    w.resolve("5/mods/Nested"), w.resolve("4/mods/ZombieBuddyExtra"));
            equal(Launcher.installed(w), expected, "filtering/sorting");
            equal(Launcher.installed(root.resolve("missing")), List.of(), "missing root");
            try {
                Files.createDirectories(root.resolve("outside/mods/Evil"));
                Files.createSymbolicLink(w.resolve("1/mods/Linked"), root.resolve("outside/mods/Evil"));
                Files.createSymbolicLink(root.resolve("workshop-link"), w);
                equal(Launcher.installed(w), expected, "symlinks excluded");
                equal(Launcher.installed(root.resolve("workshop-link")), List.of(), "symlink root excluded");
            } catch (UnsupportedOperationException | IOException | SecurityException e) { System.out.println("SKIP symlink checks (unsupported)"); }
        } finally { deleteTree(root); }
    }
    static void testUntrustedNames() {
        String name = "<html><img src=x onerror=alert(1)>";
        Path path;
        try { path = Path.of("untrusted", name, name); }
        catch (InvalidPathException e) { System.out.println("SKIP renderer HTML path on this OS"); return; }
        var list = new Launcher.Picker();
        list.setSize(600, 80);
        for (var stamp : List.of("", "2026.12.14 19:47")) {
            var item = new Launcher.Item(path, stamp.isEmpty() ? "#123" : "Sandbox", stamp);
            list.setListData(new Launcher.Item[]{item});
            var label = (JLabel)list.getCellRenderer().getListCellRendererComponent(list,item,0,false,false);
            equal(label.getText(), name, "folder name");
            check(label.getClientProperty(BasicHTML.propertyKey) == null, "HTML in mod or world name");
            var hover = new java.awt.event.MouseEvent(list, java.awt.event.MouseEvent.MOUSE_MOVED,0,0,10,10,0,false);
            check(!BasicHTML.isHTMLString(list.getToolTipText(hover)), "HTML in tooltip");
        }
    }
    static void testControls() {
        testUntrustedNames();
        var list = new Launcher.Picker();
        var rows = new Launcher.Item[500];
        for (int i=0; i<rows.length; i++) rows[i] = new Launcher.Item(Path.of("Mod " + i),"#" + i,"");
        list.setListData(rows);
        list.flip(499);
        list.setListData(new Launcher.Item[]{rows[2]});
        list.flip(0);
        list.setListData(rows);
        equal(List.copyOf(list.checked), List.of(rows[499].path(), rows[2].path()), "selection across search");
        list.flip(499);
        equal(list.checked, Set.of(rows[2].path()), "uncheck after filter");
        equal(Launcher.searchKey("My-Mod 1_한글"), "mymod1한글", "search");
        var root = Path.of("library");
        equal(Launcher.source(root.resolve("123/mods/folder"), root), "#123", "Workshop number");
        var slider = Launcher.memorySlider(6);
        slider.setValue(13);
        equal(slider.getValue(), 13, "adjust memory");
        equal(slider.getMinimum(), 2, "minimum");
        equal(slider.getMaximum(), 32, "maximum");
    }
    static void testWorlds() throws Exception {
        for (boolean mods : List.of(false, true)) {
            check(Launcher.failure("ZG_CACHE done\nZG_GAME_EXIT -1073741502\r\n", mods)
                    .contains("-1073741502"), "Windows game exit code");
            check(!Launcher.failure("ZG_GAME_EXIT 6 fake", mods).contains("play-smoke"), "malformed exit code");
            check(Launcher.failure("Windows AppContainer sandbox self-test failed (game, detached): STATUS_DLL_INIT_FAILED (0xC0000142)", mods)
                    .contains("0xC0000142"), "Windows probe initialization failure");
            String diagnostic = Launcher.failure("Windows AppContainer launch: LPAC: AccessCheck: Win32 error 87\nprivate", mods);
            check(diagnostic.contains("LPAC: AccessCheck: Win32 error 87") && !diagnostic.contains("private"), "Windows failure stage");
            check(Launcher.failure("Windows AppContainer self-test", mods).contains("ready"), "AppContainer check");
            check(Launcher.failure("BLOCKED: Windows offline only", mods).contains("offline"), "offline mode");
        }
        check(Launcher.failure("cannot prepare selected mod: mod storage limit", false)
                .contains("Free up disk space"), "explain the size limit");
        check(Launcher.failure("cannot prepare selected mod: map list changed since game start", false)
                .contains("Restart"), "explain a changed map");
        Path root = Files.createTempDirectory("launcher-import-");
        try {
            equal(Launcher.worlds(root), List.of(), "no local worlds");
            Path saves = root.resolve("Saves");
            for (String name : List.of("Rising/내 월드", "Sandbox/Newer", "Multiplayer/server", "Sandbox/.hidden", "Sandbox/incomplete")) {
                Path world = Files.createDirectories(saves.resolve(name));
                Files.writeString(world.resolve("players.db"), "player");
                if (!name.endsWith("incomplete")) Files.writeString(world.resolve("map_ver.bin"), "42");
            }
            if (!System.getProperty("os.name").startsWith("Windows"))
                Files.createSymbolicLink(saves.resolve("Rising/alias"), saves.resolve("Rising/내 월드"));
            Files.setLastModifiedTime(saves.resolve("Rising/내 월드/players.db"), java.nio.file.attribute.FileTime.fromMillis(1000));
            equal(Launcher.worlds(root).stream().map(Launcher.World::path).toList(),
                    List.of(Path.of("Sandbox/Newer"), Path.of("Rising/내 월드")), "complete single-player worlds, newest first");
        } finally { deleteTree(root); }
    }
    static void testProgress() throws IOException {
        var phases = new ArrayList<String>();
        byte[] output = ("ZG_CACHE 500\r\nZG_CACHE bad\nZG_CACHE done\n" + "x".repeat(9000)).getBytes();
        byte[] detail = Launcher.launchOutput(new java.io.ByteArrayInputStream(output), phases::add, text -> { throw new AssertionError(); });
        equal(phases, List.of("Preparing files 500", "Starting game…"), "Windows cache phases");
        equal(detail.length, 8192, "bounded launch output");
        var copies = new ArrayList<String>();
        String encoded = java.util.Base64.getEncoder().encodeToString(
            "한글\r\ntrace\u202e".getBytes(java.nio.charset.StandardCharsets.UTF_8));
        String stream = "ZG_COPY bad!\nZG_COPY " + "A".repeat(50000) + "\nZG_COPY " + encoded + "\r\n";
        detail = Launcher.launchOutput(new java.io.ByteArrayInputStream(stream.getBytes()), phases::add, copies::add);
        equal(copies, List.of("한글\ntrace"), "bounded manual clipboard preview");
        equal(detail.length, 0, "exclude clipboard text from diagnostics");
        check(Launcher.failure("local agent JAR verification failed", false).contains("-local.zip"), "local guidance");
        check(Launcher.failure("Steam Workshop agent JAR", false).contains("-local.zip"), "pre-release guidance");
        equal(Launcher.Progress.parse("ZG_PROGRESS settings-backup 0").percent(), 0, "settings backup");
        equal(Launcher.Progress.parse("ZG_PROGRESS worlds 43").percent(), 43, "world progress");
        equal(Launcher.Progress.parse("ZG_PROGRESS finish 99").percent(), 99, "pending commit");
        for (String line : List.of("1797400000000000", "ZG_PROGRESS worlds 100", "ZG_PROGRESS worlds -1",
                "ZG_PROGRESS unknown 80", "ZG_PROGRESS worlds 20 extra"))
            equal(Launcher.Progress.parse(line), null, "ignore non-progress output");
    }
    static void testBackups() throws Exception {
        Path root = Files.createTempDirectory("launcher-backup-");
        try {
            var dir = root.resolve("backups");
            check(Launcher.backups(dir).isEmpty(), "no backups");
            Files.createDirectory(dir);
            for (String name : List.of("1797300000000000", "1797400000000000", "1797350000000000-settings", ".incomplete", "123"))
                Files.createDirectory(dir.resolve(name));
            Files.createFile(dir.resolve("1797900000000000"));
            equal(Launcher.backups(dir).stream().map(Launcher.Backup::id).toList(),
                    List.of("1797400000000000", "1797350000000000-settings", "1797300000000000"), "only dated folders, newest first");
        } finally { deleteTree(root); }
    }
    static void testSteam() throws Exception {
        for (String path : List.of("C:\\Game Files\\좀보이드\\ZombieGuard.exe",
                "/Users/test user/Applications/ZombieGuard.app/Contents/MacOS/szb-launch", "/opt/ZombieGuard")) {
            equal(Launcher.steamOption(path), "\"" + path + "\" steam %command%", "Steam command");
        }
        for (String bad : List.of("/user/\"app", "/user/$dir", "/app\nx", "/tmp/%command%")) {
            try { Launcher.steamOption(bad); throw new AssertionError("unsafe Steam option"); }
            catch (IllegalArgumentException expected) {}
        }
        if (System.getProperty("os.name").startsWith("Windows")) return;
        Path dir = Files.createTempDirectory("steam play ");
        try {
            Path exe = dir.resolve("ZombieGuard"), mod = Files.createDirectory(dir.resolve("My Mod"));
            Files.writeString(exe, "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\n");
            check(exe.toFile().setExecutable(true), "test launcher permissions");
            var options = new Launcher.Options("", 4, List.of(mod), true, true);
            var config = dir.resolve(".zombieguard/launcher.properties");
            options.write(config);
            Files.writeString(config, "screen=1280x720\n", StandardOpenOption.APPEND);
            var launch = new ProcessBuilder(Path.of(System.getProperty("java.home"), "bin/java").toString(),
                    "-Djava.awt.headless=true", "-Duser.home=" + dir, "-cp", System.getProperty("java.class.path"),
                    "Launcher", exe.toString(), dir.toString(), "", "steam").inheritIO();
            check(launch.start().waitFor() == 0, "skip launcher must not need a window");
            equal(Files.readAllLines(dir.resolve("ZombieGuard.args")),
                    List.of("play-ui", "--allow-unsigned-mods", "4", "auto", mod.toString()), "Steam keeps settings");

            String id = "a".repeat(32);
            Path profile = Files.createDirectories(config.resolveSibling("profiles").resolve(id));
            Files.writeString(profile.resolve("name.txt"), "시점 + 최적화");
            Files.writeString(profile.resolve("installed.txt"), "mods-0123456789abcdef\n" + dir.resolve("offline") + "\n");
            new Launcher.Options("", 9, List.of(), true, false).write(profile.resolve("launcher.properties"));
            Path active = config.resolveSibling("active-profile");
            Files.writeString(active, id);
            check(launch.start().waitFor() == 0, "named Steam profile");
            equal(Files.readAllLines(dir.resolve("ZombieGuard.args")),
                    List.of("--profile", id, "play-ui", "9", "auto"), "Steam uses only the active installation");
            Files.delete(active);

            // The Steam process must stay alive through the game's shutdown.
            Files.writeString(exe, """
                    #!/bin/sh
                    : > "$0.ready"
                    read -r request
                    sleep 0.3
                    touch "$0.saved"
                    """);
            Process steam = launch.start();
            try {
                Path ready = dir.resolve("ZombieGuard.ready");
                for (int i = 0; i < 5000 && !Files.exists(ready); i++) Thread.sleep(1);
                check(Files.exists(ready), "Steam session did not start");
                steam.destroy();
                check(steam.waitFor(5, java.util.concurrent.TimeUnit.SECONDS), "Steam Stop timed out");
                check(Files.exists(dir.resolve("ZombieGuard.saved")), "Steam stopped before game exit");
            } finally {
                if (steam.isAlive()) steam.destroyForcibly();
            }
        } finally { deleteTree(dir); }
    }

    static void testOptions() throws Exception {
        Path root = Files.createTempDirectory("launcher-options-");
        try {
            Path config = root.resolve("settings");
            var first = Launcher.Options.read(config);
            check(!first.skipLauncher(), "show launcher by default");
            check(!first.allowUnsignedMods(), "unsigned mods off by default");
            equal(first.command("app", root, null).command(), List.of("app", "play-ui", "6", "auto"), "one click");
            equal(first.command("app", root, "192.0.2.2").command(), List.of("app", "multiplayer-ui", "6", "auto", "192.0.2.2"), "multiplayer");
            check(!Files.exists(config), "wrote preferences without Apply");
            Path mod = Files.createDirectory(root.resolve("모드 1"));
            Path folder = root.resolve("ProjectZomboid-42.22");
            boolean mac = System.getProperty("os.name").startsWith("Mac");
            Path game = mac ? folder.resolve("Project Zomboid.app/Contents") : folder;
            Path jar = game.resolve(mac ? "Java/projectzomboid.jar" : "projectzomboid.jar");
            Files.createDirectories(jar.getParent());
            Files.createFile(jar);
            var o = new Launcher.Options("42.22", 13, List.of(mod), true, true);
            o.write(config);
            equal(Launcher.Options.read(config), o, "restore settings");
            check(o.withMods(List.of()).skipLauncher(), "mod changes preserve Steam choice");
            check(o.withMods(List.of()).allowUnsignedMods(), "mod changes preserve unsigned choice");
            Files.writeString(config, Files.readString(config).replace("skipLauncher=true", "").replace("allow_unsigned_mods=true", ""));
            equal(Launcher.Options.read(config), new Launcher.Options(o.version(), o.memory(), o.selected(), false, false),
                    "older settings keep all choices and block unsigned mods");
            Files.writeString(config, "allow_unsigned_mods=yes\n", StandardOpenOption.APPEND);
            check(!Launcher.Options.read(config).allowUnsignedMods(), "invalid setting must not enable unsigned mods");
            var command = o.command("app", root, null);
            equal(o.command("app", root, "192.0.2.2:16262").command(),
                    List.of("app", "multiplayer-ui", "--allow-unsigned-mods", "13", "auto", "192.0.2.2:16262", mod.toString()), "server before mods");
            equal(command.command(), List.of("app", "play-ui", "--allow-unsigned-mods", "13", "auto", mod.toString()), "launch options");
            equal(command.environment().get("SZB_GAME_DIR"), game.toString(), "game selection");
            Files.delete(mod);
            try { o.command("app", root, "192.0.2.2"); throw new AssertionError("missing mod ignored"); }
            catch (IOException expected) {}
            first.write(config);
            equal(Launcher.Options.read(config), first, "clear selection");
            for (String bad : List.of("1", "33", "02", "+2", "6.5", "6m", "-Xmx8g")) {
                Files.writeString(config, "memory=" + bad);
                try { Launcher.Options.read(config); throw new AssertionError("invalid memory " + bad); }
                catch (IllegalArgumentException expected) {}
            }
            for (String key : List.of("version", "memory", "screen")) {
                first.write(config);
                Files.writeString(config, "\n" + key + "=../outside\n", StandardOpenOption.APPEND);
                try { Launcher.Options.read(config); throw new AssertionError("invalid " + key); }
                catch (IllegalArgumentException expected) {}
            }
        } finally { deleteTree(root); }
    }
    public static void main(String[] args) throws Exception {
        int failed = 0;
        try { testInstalled(); System.out.println("PASS installed"); } catch (Throwable e) { failed++; e.printStackTrace(); }
        try { SwingUtilities.invokeAndWait(LauncherTest::testControls); System.out.println("PASS names and controls"); } catch (Throwable e) { failed++; e.printStackTrace(); }
        try { testOptions(); System.out.println("PASS options"); } catch (Throwable e) { failed++; e.printStackTrace(); }
        testWorlds();
        testProgress();
        testBackups();
        testSteam();
        if (failed > 0) throw new AssertionError(failed + " launcher test(s) failed");
        System.out.println("LauncherTest OK");
    }
}
