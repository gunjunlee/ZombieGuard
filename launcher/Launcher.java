import java.awt.*;
import java.awt.event.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.List;
import javax.swing.*;
import javax.swing.border.EmptyBorder;
import javax.swing.plaf.basic.BasicButtonUI;

import static java.nio.file.LinkOption.NOFOLLOW_LINKS;

// The desktop process sees directory names only. Only the game loads mods.
public final class Launcher {
    static final Color INK = new Color(0x121a26), TEXT = new Color(0xfff5df),
        PAPER = new Color(0xefe7d0), PRINT = new Color(0x2b2a24), MUTE = new Color(0x706952),
        RULE = new Color(0xcfc4a6), BOARD = new Color(0xdad0b4), RED = new Color(0x9e3827),
        HOVER = new Color(0x28394a), GOLD = new Color(0xffaa60);

    static final List<String> SCREENS = List.of("auto", "1280x720", "1600x900", "1920x1080", "fullscreen");
    static final boolean LPAC = Boolean.getBoolean("zombieguard.lpac");
    static final int MIN_GB = 2, DEFAULT_GB = 6, MAX_GB = 32;
    static final String VERSION_PATTERN = "[0-9]+(?:[.][0-9]+){1,3}";
    static final Path CONFIG = Path.of(System.getProperty("user.home"), ".zombieguard", "launcher.properties");
    final String executable, build;
    final Path common, workshop;
    final boolean steam;
    final JFrame frame = new JFrame("ZombieGuard");
    final JButton play = button("", () -> { if (this.session == null) start(null); else stop(); });
    final JButton multiplayer = button(tr("멀티플레이", "Multiplayer"), this::join);
    final JButton mods = button("", this::chooseMods);
    final JButton profiles = button("", this::chooseProfile);
    final JButton settings = button(tr("고급 옵션", "Advanced"), this::advanced);
    final JButton transfer = button(tr("세이브 가져오기", "Import saves"), () -> {
        if (this.session == null) chooseImport();
        else previewCopy();
    });
    String pendingCopy;
    Options options;
    Profile profile;
    Process session;
    String lastServer = "";

    record Profile(String id, String name) {
        static final Profile DEFAULT = new Profile("", tr("기본", "Default"));
        static final Path ROOT = CONFIG.resolveSibling("profiles");
        static final Path ACTIVE = CONFIG.resolveSibling("active-profile");

        Profile {
            if ((!id.isEmpty() && !id.matches("[0-9a-f]{32}")) || name.isBlank()
                    || !name.matches("[\\p{L}\\p{M}\\p{N} ._()+-]{1,32}"))
                throw new IllegalArgumentException("Invalid profile");
        }

        boolean named() { return !id.isEmpty(); }
        Path base() { return named() ? ROOT.resolve(id) : CONFIG.getParent(); }
        Path config() { return base().resolve("launcher.properties"); }

        static String read(Path path, int limit) throws IOException {
            if (!Files.isRegularFile(path, NOFOLLOW_LINKS)) throw new IOException("Missing profile data");
            try (var in = Files.newInputStream(path, NOFOLLOW_LINKS)) {
                byte[] data = in.readNBytes(limit + 1);
                if (data.length > limit) throw new IOException("Profile data too large");
                return new String(data, StandardCharsets.UTF_8);
            }
        }

        static Profile load(String id) throws IOException {
            if (!id.matches("[0-9a-f]{32}") || !Files.isDirectory(ROOT, NOFOLLOW_LINKS)
                    || !Files.isDirectory(ROOT.resolve(id), NOFOLLOW_LINKS))
                throw new IOException("Invalid profile directory");
            return new Profile(id, read(ROOT.resolve(id).resolve("name.txt"), 256));
        }

        static Profile active() throws IOException {
            if (Files.notExists(ACTIVE, NOFOLLOW_LINKS)) return DEFAULT;
            return load(read(ACTIVE, 32));
        }

        static List<Profile> all() throws IOException {
            var items = new ArrayList<Profile>();
            if (!Files.notExists(ROOT, NOFOLLOW_LINKS)) {
                if (!Files.isDirectory(ROOT, NOFOLLOW_LINKS)) throw new IOException("Invalid profiles folder");
                try (var paths = Files.newDirectoryStream(ROOT)) {
                    for (var dir : paths) {
                        if (Files.isDirectory(dir, NOFOLLOW_LINKS) && Files.isRegularFile(dir.resolve("name.txt"), NOFOLLOW_LINKS))
                            items.add(load(dir.getFileName().toString()));
                    }
                }
                items.sort(Comparator.comparing(Profile::name, String.CASE_INSENSITIVE_ORDER));
            }
            items.addFirst(DEFAULT);
            return items;
        }

        static Profile create(String name) throws IOException {
            var next = new Profile(UUID.randomUUID().toString().replace("-", ""), name.strip());
            if (all().stream().anyMatch(p -> p.name.equalsIgnoreCase(next.name)))
                throw new IllegalArgumentException("Duplicate profile name");
            Files.createDirectories(ROOT);
            Files.createDirectory(next.base());
            return next;
        }

        Options options() throws IOException {
            if (!named()) return Options.read(CONFIG);
            if (!Files.isRegularFile(config(), NOFOLLOW_LINKS)) throw new IOException("Missing profile settings");
            // The first line identifies the private copy. Source paths are labels for the picker only.
            var lines = read(base().resolve("installed.txt"), 1 << 20).lines().toList();
            if (lines.isEmpty() || !lines.getFirst().matches("mods-[a-zA-Z0-9]{16}"))
                throw new IOException("Invalid installation");
            return Options.read(config()).withMods(lines.stream().skip(1).map(Path::of).toList());
        }

        void select() throws IOException {
            if (!named()) { Files.deleteIfExists(ACTIVE); return; }
            Path tmp = Files.createTempFile(ACTIVE.getParent(), "profile-", ".tmp");
            try {
                Files.writeString(tmp, id);
                Files.move(tmp, ACTIVE, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            } finally { Files.deleteIfExists(tmp); }
        }

        ArrayList<String> command(String exe) {
            var args = new ArrayList<>(List.of(exe));
            if (named()) args.addAll(List.of("--profile", id));
            return args;
        }
    }

    record Options(String version, int memory, List<Path> selected, boolean skipLauncher, boolean allowUnsignedMods) {
        Options {
            if ((!version.isEmpty() && !version.matches(VERSION_PATTERN))
                    || memory < MIN_GB || memory > MAX_GB
                    || selected.stream().anyMatch(p -> !p.isAbsolute() || p.getParent() == null))
                throw new IllegalArgumentException("Invalid settings");
            selected = List.copyOf(selected);
        }

        static Options read(Path path) throws IOException {
            if (Files.notExists(path)) return new Options("", DEFAULT_GB, List.of(), false, false);
            Properties p = new Properties();
            try (var in = Files.newInputStream(path, NOFOLLOW_LINKS)) { p.load(in); }
            List<Path> mods = new ArrayList<>();
            while (p.containsKey("mod." + mods.size())) mods.add(Path.of(p.getProperty("mod." + mods.size())));
            // Validate older files, but leave resolution and fullscreen to the game.
            if (!SCREENS.contains(p.getProperty("screen", "auto"))) throw new IllegalArgumentException("Invalid display");
            String gb = p.getProperty("memory", "");
            if (!gb.matches("[1-9][0-9]?")) throw new IllegalArgumentException("Invalid memory");
            return new Options(p.getProperty("version", ""), Integer.parseInt(gb), mods,
                    "true".equals(p.getProperty("skipLauncher")), "true".equals(p.getProperty("allow_unsigned_mods")));
        }

        Options withMods(List<Path> mods) {
            return new Options(version, memory, mods, skipLauncher, allowUnsignedMods);
        }

        void write(Path path) throws IOException {
            Properties p = new Properties();
            p.setProperty("version", version);
            p.setProperty("memory", Integer.toString(memory));
            p.setProperty("skipLauncher", Boolean.toString(skipLauncher));
            p.setProperty("allow_unsigned_mods", Boolean.toString(allowUnsignedMods));
            for (int i=0; i<selected.size(); i++) p.setProperty("mod." + i, selected.get(i).toString());
            Files.createDirectories(path.getParent());
            Path temp = Files.createTempFile(path.getParent(), "launcher-", ".tmp");
            try {
                try (var out = Files.newOutputStream(temp)) { p.store(out, null); }
                Files.move(temp, path, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            } finally { Files.deleteIfExists(temp); }
        }

        ProcessBuilder command(String exe, Path common, String server) throws IOException {
            return command(exe, common, server, Profile.DEFAULT);
        }

        ProcessBuilder command(String exe, Path common, String server, Profile profile) throws IOException {
            var args = profile.command(exe);
            args.add(server == null ? "play-ui" : "multiplayer-ui");
            if (allowUnsignedMods) args.add("--allow-unsigned-mods");
            args.add(Integer.toString(memory));
            args.add("auto");
            if (server != null) args.add(server);
            if (!profile.named()) for (Path path : selected) {
                if (!Files.isDirectory(path, NOFOLLOW_LINKS)) throw new IOException("mod directory");
                args.add(path.toString());
            }
            ProcessBuilder command = new ProcessBuilder(args).redirectErrorStream(true);
            if (!version.isEmpty()) {
                Path root = versionRoot(common.resolve("ProjectZomboid-" + version));
                command.environment().put("SZB_GAME_DIR", root.toString());
            }
            return command;
        }
    }

    // Alternate copies are only passed to the game process, never used to start the UI.
    static Path versionRoot(Path folder) throws IOException {
        if (!Files.isDirectory(folder, NOFOLLOW_LINKS)) throw new IOException("game version");
        boolean mac = System.getProperty("os.name").startsWith("Mac");
        Path root = mac ? folder.resolve("Project Zomboid.app/Contents") : folder;
        if (System.getProperty("os.name").startsWith("Linux")
                && !Files.exists(root.resolve("projectzomboid.jar"), NOFOLLOW_LINKS)
                && Files.isDirectory(root.resolve("projectzomboid"), NOFOLLOW_LINKS))
            root = root.resolve("projectzomboid");
        Path jar = root.resolve(mac ? "Java/projectzomboid.jar" : "projectzomboid.jar");
        if (!Files.isRegularFile(jar, NOFOLLOW_LINKS) || !jar.toRealPath().startsWith(folder.toRealPath()))
            throw new IOException("game version");
        return root;
    }

    static String tr(String ko, String en) {
        return Locale.getDefault().getLanguage().equals("ko") ? ko : en;
    }

    static JLabel label(String text, int size, Color color) {
        JLabel l = new JLabel(text);
        l.setFont(new Font(Font.DIALOG, size >= 18 ? Font.BOLD : Font.PLAIN, size));
        l.setForeground(color);
        return l;
    }

    static JPanel row(Component... parts) {
        JPanel p = new JPanel();
        p.setOpaque(false);
        p.setLayout(new BoxLayout(p, BoxLayout.X_AXIS));
        for (Component c : parts) {
            if (p.getComponentCount() > 0) p.add(Box.createHorizontalStrut(10));
            p.add(c);
        }
        return p;
    }

    static JButton button(String title, Runnable action) {
        var b = new JButton(title) {
            protected void paintComponent(Graphics g) {
                var fill = getBackground();
                boolean dark = fill.equals(INK);
                boolean link = fill.equals(PAPER);
                boolean hot = isEnabled() && (getModel().isRollover() || getModel().isPressed());
                int w = getWidth(), h = getHeight();
                g.setColor(!isEnabled() ? MUTE : hot ? (dark ? HOVER : link ? BOARD : fill.darker()) : fill);
                if (!link || hot) g.fillRect(0, 0, w, h);
                if (!dark && !link) {
                    g.setColor(new Color(0x38000000, true));
                    g.fillRect(0, h-3, w, 3);
                }
                super.paintComponent(g);
                if (isFocusOwner() && isEnabled()) {
                    g.setColor(dark ? GOLD : getForeground());
                    if (dark) g.fillRect(0, 8, 3, h-16);
                    else g.drawRect(3, 3, w-7, h-9);
                }
            }
        };
        b.setUI(new BasicButtonUI() {
            protected void paintText(Graphics g, AbstractButton button, Rectangle r, String text) {
                g.setColor(button.isEnabled() ? button.getForeground() : PAPER);
                g.drawString(text, r.x, r.y + g.getFontMetrics().getAscent());
            }
        });
        b.setContentAreaFilled(false);
        b.setRolloverEnabled(true);
        b.setFont(new Font(Font.DIALOG, Font.BOLD, 14));
        b.setForeground(PRINT);
        b.setBackground(BOARD);
        b.setBorder(new EmptyBorder(10, 19, 12, 19));
        b.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        if (action != null) b.addActionListener(e -> action.run());
        return b;
    }

    static JButton primary(String text, Runnable action) {
        var b = button(text, action);
        b.setForeground(TEXT);
        b.setBackground(RED);
        return b;
    }

    static JPanel group(LayoutManager layout) {
        var panel = new JPanel(layout);
        panel.setOpaque(false);
        return panel;
    }

    static JPanel paper() {
        var panel = new JPanel(new BorderLayout(0, 16)) {
            protected void paintComponent(Graphics g) {
                super.paintComponent(g);
                var grain = new Random(42);
                int w = getWidth(), h = getHeight();
                g.setColor(new Color(0x09937340, true));
                for (int i=0; i<w*h/26; i++) g.fillRect(grain.nextInt(w), grain.nextInt(h), 2, 1);
                g.setColor(new Color(0x17000000,true));
                g.fillRect(0,0,5,h);
                for (int y=35; y<h-18; y+=47) {
                    g.setColor(new Color(0xfff6d6));
                    g.fillOval(11,y+2,10,10);
                    g.setColor(INK);
                    g.fillOval(11,y,10,10);
                    g.fillRect(0,y+2,16,6);
                    g.setColor(MUTE);
                    g.fillRect(0,y+3,16,2);
                }
            }
        };
        panel.setBackground(PAPER);
        panel.setBorder(new EmptyBorder(23, 38, 23, 26));
        return panel;
    }

    final JPanel home = new JPanel(new BorderLayout());

    void showHome() {
        frame.setContentPane(home);
        frame.getRootPane().setDefaultButton(play);
        frame.getRootPane().unregisterKeyboardAction(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0));
        frame.revalidate();
        frame.repaint();
        play.requestFocusInWindow();
    }

    void page(String title, Component tools, Component body, JPanel footer) {
        var sheet = paper();
        var heading = group(new BorderLayout(14,0));
        heading.add(label(title, 26, PRINT), BorderLayout.WEST);
        if (tools != null) heading.add(tools, BorderLayout.EAST);
        heading.setBorder(BorderFactory.createCompoundBorder(
                BorderFactory.createMatteBorder(0,0,2,0,PRINT), new EmptyBorder(0,0,10,0)));
        sheet.add(heading, BorderLayout.NORTH);
        sheet.add(body);
        sheet.add(footer, BorderLayout.SOUTH);
        var screen = group(new BorderLayout());
        var cover = new JPanel(new BorderLayout());
        cover.setBackground(INK);
        cover.add(artwork(402,0,207,288,276,384), BorderLayout.NORTH);
        var logo = group(new FlowLayout(FlowLayout.CENTER, 0, 26));
        logo.add(artwork(36,63,297,165,198,110));
        cover.add(logo, BorderLayout.SOUTH);
        screen.add(cover, BorderLayout.WEST);
        screen.add(sheet);
        frame.getRootPane().setDefaultButton(null);
        frame.getRootPane().registerKeyboardAction(e -> showHome(), KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0),
                JComponent.WHEN_IN_FOCUSED_WINDOW);
        frame.setContentPane(screen);
        frame.revalidate();
        frame.repaint();
    }

    JPanel actions(JButton submit, Component... extra) {
        var footer = row(submit, button(tr("취소","Cancel"), this::showHome));
        for (var c : extra) {
            footer.add(Box.createHorizontalStrut(12));
            footer.add(c);
        }
        return footer;
    }

    // The title and the sunset occupy separate regions of the original pixel art.
    static JComponent artwork(int x, int y, int w, int h, int width, int height) {
        Image image = new ImageIcon(Launcher.class.getResource("/landscape.png")).getImage();
        var panel = new JComponent() {
            protected void paintComponent(Graphics g) {
                g.drawImage(image, 0, 0, getWidth(), getHeight(), x, y, x+w, y+h, this);
                if (width == 276) {
                    for (int i=0; i<24; i++) {
                        g.setColor(new Color(18,26,38,255-i*11));
                        g.fillRect(0,height-4-i*4,width,4);
                    }
                } else if (width == 198) {
                    g.setColor(INK);
                    g.fillRect(176,55,22,55);
                }
            }
        };
        panel.setPreferredSize(new Dimension(width, height));
        panel.setMaximumSize(panel.getPreferredSize());
        return panel;
    }

    static void menuItem(JPanel menu, JButton item, int... pixels) {
        item.setIcon(new Icon() {
            public int getIconWidth() { return 18; }
            public int getIconHeight() { return 18; }
            public void paintIcon(Component c, Graphics g, int x, int y) {
                g.setColor(!item.isEnabled() ? HOVER : item.getModel().isRollover() ? TEXT : GOLD);
                for (int row=0; row<pixels.length; row++)
                    for (int col=0; col<9; col++)
                        if ((pixels[row] & (256 >> col)) != 0) g.fillRect(x+col*2, y+row*2, 2, 2);
            }
        });
        item.setIconTextGap(16);
        item.setBackground(INK);
        item.setForeground(TEXT);
        item.setHorizontalAlignment(SwingConstants.LEFT);
        item.setFont(new Font(Font.DIALOG, Font.BOLD, 16));
        item.setMaximumSize(new Dimension(220, 48));
        item.setBorder(new EmptyBorder(12, 15, 12, 8));
        item.setAlignmentX(.5f);
        menu.add(Box.createVerticalStrut(4));
        menu.add(item);
    }

    Launcher(String exe, Path library, String build, Options options, boolean steam) {
        this(exe, library, build, options, steam, Profile.DEFAULT);
    }

    Launcher(String exe, Path library, String build, Options options, boolean steam, Profile profile) {
        this.executable = exe;
        this.profile = profile;
        this.steam = steam;
        this.common = library.resolve("common");
        this.workshop = library.resolve("workshop/content/108600");
        this.build = build;
        this.options = options;
        Image icon = new ImageIcon(Launcher.class.getResource("/icon_beta_128.png")).getImage();
        frame.setIconImage(icon);
        if (Taskbar.isTaskbarSupported() && Taskbar.getTaskbar().isSupported(Taskbar.Feature.ICON_IMAGE))
            Taskbar.getTaskbar().setIconImage(icon);
        JPanel main = home;
        main.setBackground(INK);
        var menu = new JPanel();
        menu.setOpaque(false);
        menu.setLayout(new BoxLayout(menu, BoxLayout.Y_AXIS));
        menu.setBorder(new EmptyBorder(28,24,16,24));
        var title = artwork(36,63,297,165,198,110);
        title.setAlignmentX(.5f);
        menu.add(title);
        menu.add(Box.createVerticalStrut(14));
        var caption = label(tr("프로필", "PROFILE"), 12, GOLD);
        caption.setAlignmentX(.5f);
        menu.add(caption);
        menuItem(menu, profiles, 0x7c,0x82,0x82,0x7c,0,0xfe,0x101,0x101,0x1ff);
        profiles.setFont(new Font(Font.DIALOG, Font.BOLD, 15));
        profiles.setIconTextGap(10);
        profiles.setPreferredSize(new Dimension(220,40));
        profiles.setMaximumSize(profiles.getPreferredSize());
        profiles.setBorder(new EmptyBorder(8,10,8,8));
        menu.add(Box.createVerticalStrut(10));
        play.setFont(new Font(Font.DIALOG, Font.BOLD, 21));
        play.setAlignmentX(.5f);
        play.setPreferredSize(new Dimension(220, 54));
        play.setMaximumSize(play.getPreferredSize());
        menu.add(play);
        menu.add(Box.createVerticalStrut(12));
        menuItem(menu, multiplayer, 0,0xcc,0xcc,0xcc,0,0x1de,0x1de,0x1de,0);
        menuItem(menu, mods, 0x1ef,0x129,0x129,0x1ef,0,0x1ef,0x129,0x129,0x1ef);
        menuItem(menu, transfer, 16,16,16,0x7c,0x38,16,0x101,0x101,0x1ff);
        menuItem(menu, settings, 0x38,0xba,0x1ff,0xee,0x1c7,0xee,0x1ff,0xba,0x38);
        main.add(menu, BorderLayout.WEST);
        main.add(artwork(336,0,420,288,716,540));
        frame.setContentPane(main);
        frame.setResizable(false);
        frame.addWindowListener(new WindowAdapter() {
            public void windowClosing(WindowEvent e) { if (session != null) stop(); }
        });
        idle();
        frame.getRootPane().setDefaultButton(play);
        frame.pack();
        frame.setLocationRelativeTo(null);
        frame.setVisible(true);
    }

    void idle() {
        session = null;
        profiles.setText(profile.name + "   ▾");
        profiles.getAccessibleContext().setAccessibleName(tr("프로필 ", "Profile ") + profile.name);
        profiles.setToolTipText(profile.name);
        profiles.setEnabled(true);
        play.setText(tr("▶   실행", "▶   Play"));
        play.setForeground(INK);
        play.setBackground(GOLD);
        play.setEnabled(true);
        multiplayer.setEnabled(!LPAC);
        if (LPAC) {
            multiplayer.setText(tr("오프라인 전용", "Offline only"));
            multiplayer.setToolTipText(tr("AppContainer 실험 모드", "Experimental AppContainer mode"));
        }
        mods.setText(tr("모드", "Mods") + (options.selected.isEmpty() ? "" : "  " + options.selected.size()));
        mods.setEnabled(true);
        settings.setEnabled(true);
        pendingCopy = null;
        transfer.setText(tr("세이브 가져오기", "Import saves"));
        transfer.setEnabled(true);
        frame.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE);
    }

    void save(Options next) {
        try {
            (profile.named() ? next.withMods(List.of()) : next).write(profile.config());
            options = next;
            idle();
            showHome();
        } catch (IOException e) { error(tr("설정을 저장할 수 없습니다.", "Could not save settings.")); }
    }

    boolean install(Profile target, Collection<Path> paths) {
        var command = new ArrayList<>(List.of("install-mods"));
        for (Path path : paths) command.add(path.toString());
        return runTask(frame, target, command);
    }

    void switchProfile(Profile next) {
        try {
            Options loaded = next.options();
            next.select();
            profile = next;
            options = loaded;
            lastServer = "";
            idle();
            showHome();
        } catch (IOException | IllegalArgumentException e) {
            error(tr("프로필을 열 수 없습니다.", "Could not open the profile."));
        }
    }

    void createProfile(List<Profile> items) {
        var name = field("", 18);
        name.getAccessibleContext().setAccessibleName(tr("새 프로필 이름","New profile name"));
        var source = new JComboBox<String>();
        source.addItem(tr("가져오지 않음", "Start empty"));
        for (var item : items) source.addItem(item.name);
        source.getAccessibleContext().setAccessibleName(tr("가져올 프로필", "Copy from"));
        var mods = toggle(tr("설치된 모드", "Installed mods"), false);
        var launch = toggle(tr("게임 버전과 메모리", "Game version and memory"), false);
        var environment = toggle(tr("게임 사본과 설치 셸 환경", "Game copy and script installations"), false);
        var settings = toggle(tr("게임과 모드 설정", "Game and mod settings"), false);
        var saves = toggle(tr("싱글 및 멀티 세이브", "Solo and multiplayer saves"), false);
        Runnable update = () -> {
            int index = source.getSelectedIndex();
            for (var box : List.of(mods, launch, settings, saves)) {
                box.setEnabled(index > 0);
                box.setSelected(index > 0 && box != saves);
            }
            boolean available = index > 1 && (Files.isDirectory(items.get(index-1).base().resolve("environment"), NOFOLLOW_LINKS)
                    || Files.isDirectory(items.get(index-1).base().resolve("instance"), NOFOLLOW_LINKS));
            environment.setEnabled(available);
            environment.setSelected(available);
        };
        update.run();
        source.addActionListener(e -> update.run());
        environment.addActionListener(e -> { if (environment.isSelected()) launch.setSelected(true); });
        launch.addActionListener(e -> { if (!launch.isSelected()) environment.setSelected(false); });
        if (!ask(tr("새 프로필","New profile"), tr("만들기","Create"), tr("취소","Cancel"),
                row(label(tr("이름","Name"),15,PRINT), name),
                row(label(tr("가져올 프로필","Copy from"),15,PRINT), source),
                mods, launch, environment, settings, saves,
                label(tr("복사한 세이브는 원본과 따로 저장됩니다. 실행 승인은 복사하지 않습니다.",
                        "Saves are independent. Execution approvals stay behind."),14,MUTE))) return;
        Profile origin = source.getSelectedIndex() == 0 ? null : items.get(source.getSelectedIndex()-1);
        var parts = new ArrayList<String>();
        if (settings.isSelected()) parts.add("settings");
        if (saves.isSelected()) parts.add("saves");
        if (environment.isSelected()) parts.add("environment");
        createProfile(name.getText(), origin, mods.isSelected(), launch.isSelected(), parts);
    }

    void createProfile(String name, Profile source, boolean mods, boolean launch, List<String> parts) {
        try {
            Options from = source == null ? new Options("", DEFAULT_GB, List.of(), false, false) : source.options();
            Profile next = Profile.create(name);
            boolean ok = mods && source.named()
                    ? runTask(frame, next, List.of("copy-mods", source.id))
                    : install(next, mods ? from.selected : List.of());
            if (!ok) return;
            new Options(launch ? from.version : "", launch ? from.memory : DEFAULT_GB,
                    List.of(), false, false).write(next.config());
            if (!parts.isEmpty()) {
                var args = new ArrayList<>(List.of("copy-profile", source.named() ? source.id : "default"));
                args.addAll(parts);
                if (!runTask(frame, next, args)) return;
            }
            Files.writeString(next.base().resolve("name.txt"), next.name, StandardOpenOption.CREATE_NEW);
            switchProfile(next);
        } catch (IllegalArgumentException e) {
            error(tr("중복되지 않는 이름을 1~32자로 입력하세요.", "Use a unique name of 1–32 letters, digits or spaces."));
        } catch (IOException e) {
            error(tr("프로필을 만들 수 없습니다.", "Could not create the profile."));
        }
    }

    void renameProfile(Profile item) {
        var name = field(item.name, 22);
        if (!ask(tr("프로필 이름 변경","Rename profile"), tr("저장","Save"), tr("취소","Cancel"), name)) return;
        try {
            var renamed = new Profile(item.id, name.getText().strip());
            if (Profile.all().stream().anyMatch(p -> !p.id.equals(item.id) && p.name.equalsIgnoreCase(renamed.name)))
                throw new IllegalArgumentException();
            if (runTask(frame, item, List.of("rename-profile", renamed.name))) {
                if (profile.equals(item)) { profile = renamed; idle(); }
                chooseProfile();
            }
        } catch (IOException | IllegalArgumentException ex) {
            error(tr("중복되지 않는 이름을 1~32자로 입력하세요.", "Use a unique profile name of 1–32 characters."));
        }
    }

    void deleteProfile(Profile item) {
        if (confirm(tr("프로필 삭제 · ", "Delete profile · ") + item.name,
                tr("이 프로필의 월드, 백업, 모드와 게임 사본을 영구 삭제할까요?",
                   "Permanently delete this profile’s worlds, backups, mods and game copy?"),
                tr("다른 프로필과 Steam 원본은 유지됩니다.", "Other profiles and Steam files will stay."),
                tr("영구 삭제", "Delete permanently")) && runTask(frame, item, List.of("delete-profile"))) chooseProfile();
    }

    void chooseProfile() {
        List<Profile> items;
        try { items = Profile.all(); }
        catch (IOException | IllegalArgumentException e) {
            error(tr("프로필 목록을 읽을 수 없습니다.", "Could not read profiles."));
            return;
        }
        var list = new JList<>(items.toArray(Profile[]::new));
        list.setSelectionMode(ListSelectionModel.SINGLE_SELECTION);
        list.setFixedCellHeight(46);
        list.setBackground(PAPER);
        list.setCellRenderer((view, item, index, selected, focus) -> {
            var line = group(new BorderLayout());
            line.setOpaque(true);
            line.setBackground(selected ? INK : PAPER);
            line.setBorder(new EmptyBorder(0,14,0,14));
            line.add(label(item.name, 16, selected ? TEXT : PRINT));
            if (item.equals(profile))
                line.add(label(tr("사용 중", "Current"), 14, selected ? GOLD : RED), BorderLayout.EAST);
            return line;
        });
        list.setSelectedValue(profile, true);
        var body = group(new BorderLayout(0,14));
        body.add(label(tr("프로필별로 모드, 실행 설정과 세이브를 따로 보관합니다.",
                "Each profile has its own mods, launch settings and saves."),15,PRINT), BorderLayout.NORTH);
        body.add(scroll(list));
        var create = button(tr("새로 만들기", "Create"), () -> createProfile(items));
        var select = primary(tr("프로필 전환", "Switch profile"), () -> switchProfile(list.getSelectedValue()));
        var rename = link(tr("이름 변경", "Rename"), () -> renameProfile(list.getSelectedValue()));
        var delete = link(tr("삭제", "Delete"), () -> deleteProfile(list.getSelectedValue()));
        delete.setToolTipText(tr("사용 중인 프로필은 전환 후 삭제하세요.", "Switch away from an active profile before deleting it."));
        Runnable update = () -> {
            var item = list.getSelectedValue();
            rename.setEnabled(item != null && item.named());
            delete.setEnabled(rename.isEnabled() && !item.equals(profile));
            select.setEnabled(item != null);
        };
        list.addListSelectionListener(e -> update.run());
        update.run();
        page(tr("프로필", "Profiles"), row(rename, delete, create), body, actions(select));
        list.ensureIndexIsVisible(list.getSelectedIndex());
    }

    static String steamOption(String path) {
        // The Linux Steam client can expand shell syntax in launch options.
        if (!path.matches("[\\p{L}\\p{M}\\p{N} ._+()\\\\:/-]+"))
            throw new IllegalArgumentException("Unsupported Steam path");
        return "\"" + path + "\" steam %command%";
    }

    static JTextField field(String value, int columns) {
        var field = new JTextField(value, columns);
        field.setUI(new javax.swing.plaf.basic.BasicTextFieldUI());
        field.setFont(new Font(Font.DIALOG, Font.PLAIN, 15));
        field.setForeground(PRINT);
        field.setCaretColor(PRINT);
        field.setBackground(new Color(0xfbf5e4));
        field.setSelectionColor(new Color(0xeaca89));
        field.setSelectedTextColor(PRINT);
        field.setBorder(BorderFactory.createCompoundBorder(BorderFactory.createLineBorder(MUTE),new EmptyBorder(7,9,7,9)));
        return field;
    }

    static JButton link(String text, Runnable action) {
        var b = button(text,action);
        b.setForeground(RED);
        b.setBackground(PAPER);
        b.setBorder(new EmptyBorder(7,10,7,10));
        return b;
    }

    boolean ask(String title, String submit, String cancel, Component... items) {
        var dialog = dataDialog(frame, "ZombieGuard");
        var pane = group(new BorderLayout(0,20));
        pane.setOpaque(true);
        pane.setBackground(PAPER);
        pane.setBorder(new EmptyBorder(22,25,22,25));
        pane.add(label(title,21,PRINT), BorderLayout.NORTH);
        var body = Box.createVerticalBox();
        for (var c : items) {
            if (body.getComponentCount()>0) body.add(Box.createVerticalStrut(10));
            if (c instanceof JComponent part) part.setAlignmentX(0);
            body.add(c);
        }
        pane.add(body);
        boolean[] accepted = {false};
        var yes = primary(submit, () -> { accepted[0] = true; dialog.dispose(); });
        var buttons = row(yes);
        if (cancel != null) {
            var no = button(cancel,dialog::dispose);
            buttons.add(Box.createHorizontalStrut(10));
            buttons.add(no);
            dialog.getRootPane().setDefaultButton(no);
        } else dialog.getRootPane().setDefaultButton(yes);
        buttons.add(Box.createHorizontalGlue());
        pane.add(buttons,BorderLayout.SOUTH);
        dialog.setContentPane(pane);
        dialog.getRootPane().registerKeyboardAction(e -> dialog.dispose(), KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE,0),
                JComponent.WHEN_IN_FOCUSED_WINDOW);
        dialog.pack();
        dialog.setLocationRelativeTo(frame);
        dialog.setVisible(true);
        return accepted[0];
    }

    boolean confirm(String title, String message, String note, String action) {
        return ask(title, action, tr("취소","Cancel"), label(message,16,PRINT), label(note,14,MUTE));
    }

    void steamSetup() {
        String command;
        try { command = steamOption(executable); }
        catch (IllegalArgumentException e) {
            error(tr("앱을 특수 문자가 없는 폴더로 옮겨 주세요.", "Move the app to a folder without special characters."));
            return;
        }
        var path = field(command, 33);
        path.setEditable(false);
        path.setCaretPosition(0);
        if (ask(tr("Steam 연결", "Connect Steam"),tr("복사","Copy"),tr("닫기","Close"),
                label(tr("Steam → Project Zomboid → 속성 → 일반 → 실행 옵션",
                        "Steam → Project Zomboid → Properties → General → Launch Options"),15,PRINT),
                label(tr("기존 내용을 따로 보관하고 아래 한 줄로 바꾸세요.",
                        "Keep your old options, then replace them with this line."),14,PRINT),
                path, label(tr("연결을 해제하려면 기존 실행 옵션으로 되돌리세요.",
                        "Restore your old options to disconnect."),14,MUTE))) {
            path.selectAll();
            path.copy();
        }
    }

    static final class Setting extends JPanel {
        int index;
        Setting(List<String> items, int value) {
            super(new BorderLayout(2,0));
            index = value;
            setOpaque(false);
            setPreferredSize(new Dimension(454,37));
            var current = label("",15,PRINT);
            current.setHorizontalAlignment(SwingConstants.CENTER);
            current.setText(value<0 ? tr("설치된 버전을 선택하세요","Choose an installed version") : items.get(value));
            current.setForeground(value<0 ? RED : PRINT);
            add(current);
            for (int delta : new int[]{-1,1}) {
                var button = button(delta<0 ? "◀" : "▶", () -> {
                    index = index < 0 ? 0 : Math.floorMod(index+delta, items.size());
                    current.setText(items.get(index));
                    current.setForeground(PRINT);
                });
                button.setBorder(new EmptyBorder(5,14,6,14));
                if (items.size()>1 || value<0) add(button, delta<0 ? BorderLayout.WEST : BorderLayout.EAST);
            }
        }
    }

    static JSlider memorySlider(int gb) {
        var slider = new JSlider(MIN_GB, MAX_GB, gb);
        slider.setOpaque(false);
        slider.getAccessibleContext().setAccessibleName(tr("메모리 한도", "Memory limit"));
        slider.setUI(new javax.swing.plaf.basic.BasicSliderUI(slider) {
            public void paintTrack(Graphics g) {
                int y = trackRect.y + trackRect.height/2 - 3;
                g.setColor(BOARD);
                g.fillRect(trackRect.x, y, trackRect.width, 6);
                g.setColor(RED);
                g.fillRect(trackRect.x, y, thumbRect.x + thumbRect.width/2 - trackRect.x, 6);
            }
            public void paintThumb(Graphics g) {
                g.setColor(PRINT);
                g.fillRect(thumbRect.x, thumbRect.y, thumbRect.width, thumbRect.height);
                g.setColor(slider.hasFocus() ? GOLD : PAPER);
                g.fillRect(thumbRect.x+thumbRect.width/2-1, thumbRect.y+4, 2, thumbRect.height-8);
            }
            protected TrackListener createTrackListener(JSlider s) {
                return new TrackListener() {
                    public void mousePressed(MouseEvent e) {
                        if (!SwingUtilities.isLeftMouseButton(e)) return;
                        s.requestFocusInWindow();
                        s.setValue(valueForXPosition(e.getX()));
                        super.mousePressed(e);
                    }
                };
            }
        });
        return slider;
    }

    static JPanel setting(String name, JComponent control) {
        var line = group(new BorderLayout(8,0));
        line.setPreferredSize(new Dimension(0,50));
        line.add(label(name,15,PRINT));
        line.add(control,BorderLayout.EAST);
        line.setBorder(new EmptyBorder(6,0,6,0));
        return line;
    }

    static JLabel section(String title) {
        var heading = label(title,14,RED);
        heading.setFont(heading.getFont().deriveFont(Font.BOLD));
        heading.setBorder(BorderFactory.createCompoundBorder(
            BorderFactory.createMatteBorder(0,0,1,0,RULE),new EmptyBorder(4,0,6,0)));
        return heading;
    }

    void advanced() {
        var builds = new ArrayList<String>();
        try (var paths = Files.newDirectoryStream(common, "ProjectZomboid-*")) {
            for (Path p : paths) {
                String v = p.getFileName().toString().substring("ProjectZomboid-".length());
                if (!v.matches(VERSION_PATTERN)) continue;
                try { versionRoot(p); } catch (IOException unavailable) { continue; }
                builds.add(v);
            }
        } catch (IOException | DirectoryIteratorException e) {
            error(tr("게임 폴더를 열 수 없습니다.", "Could not open the game folder."));
            return;
        }
        builds.sort(Comparator.naturalOrder());
        int v = options.version.isEmpty() ? 0 : builds.contains(options.version) ? builds.indexOf(options.version)+1 : -1;
        String title = tr("Steam 설치 버전", "Steam installation");
        if (!build.isEmpty()) title += "  (" + (build.equals("27379912") ? "42.23" : build) + ")";
        builds.addFirst(title);
        var versions = new Setting(builds,v);
        var memory = memorySlider(options.memory);
        var amount = label(options.memory + " GB",16,PRINT);
        amount.setPreferredSize(new Dimension(53,36));
        memory.addChangeListener(e -> amount.setText(memory.getValue() + " GB"));
        var limit = group(new BorderLayout(12,0));
        limit.setPreferredSize(new Dimension(454,37));
        limit.add(memory);
        limit.add(row(amount, link(tr("기본값","Reset"), () -> memory.setValue(DEFAULT_GB))), BorderLayout.EAST);
        var unsigned = toggle(tr("서명 없는 Java 모드 허용", "Allow unsigned Java mods"), options.allowUnsignedMods);
        var skip = toggle(tr("Steam에서 런처 건너뛰기", "Skip launcher in Steam"), options.skipLauncher);
        var panel = Box.createVerticalBox();
        panel.add(section(tr("게임", "Game")));
        panel.add(setting(tr("게임 버전","Game version"), versions));
        panel.add(setting(tr("메모리 한도","Memory limit"), limit));
        panel.add(row(unsigned, Box.createHorizontalGlue(),
                label(tr("출처를 아는 모드만 승인하세요.", "Only approve mods you trust."), 13, MUTE)));
        panel.add(Box.createVerticalStrut(18));
        panel.add(section("Steam"));
        panel.add(Box.createVerticalStrut(10));
        panel.add(row(skip, Box.createHorizontalGlue(), button(tr("Steam 연결","Connect Steam"), this::steamSetup)));
        panel.add(Box.createVerticalStrut(15));
        panel.add(section(tr("월드와 설정", "Worlds and settings")));
        panel.add(Box.createVerticalStrut(10));
        panel.add(row(importSettings(),
                button(tr("지금 백업", "Back up now"), () -> saveData(frame,List.of("backup"))),
                button(tr("복원", "Restore"), this::chooseBackup), Box.createHorizontalGlue()));
        panel.add(Box.createVerticalStrut(9));
        panel.add(label(tr("바뀌는 설정만 백업합니다. 세이브는 복사하지 않습니다.",
                "Only affected settings are backed up. Saves are not copied."),13,MUTE));
        for (var c : panel.getComponents()) {
            if (c instanceof JComponent child) {
                child.setAlignmentX(0);
                child.setMaximumSize(new Dimension(Integer.MAX_VALUE,child.getPreferredSize().height));
            }
        }
        var apply = primary(tr("적용","Apply"), () -> {
            if (versions.index < 0) { error(tr("게임 버전을 선택하세요.", "Choose a game version.")); return; }
            save(new Options(versions.index==0 ? "" : builds.get(versions.index),
                    memory.getValue(), options.selected, skip.isSelected(), unsigned.isSelected()));
        });
        var status = switch (System.getProperty("zombieguard.package", "")) {
            case "matched" -> tr("창작마당 일치", "Workshop match");
            case "local" -> tr("테스트용 앱", "Local build");
            case "mismatch" -> tr("파일 불일치", "File mismatch");
            default -> tr("확인 불가", "Unavailable");
        };
        var version = "ZombieGuard " + System.getProperty("zombieguard.version", "");
        page(settings.getText(), row(label(version + "  ·  " + status, 14, PRINT),
                link(tr("제작 정보", "Credits"), this::credits)), panel, actions(apply));
    }

    void credits() {
        ask("ZombieGuard", tr("닫기", "Close"), null,
                label(tr("제작  ·  ZombieGuard 기여자들", "Developed by ZombieGuard contributors"), 15, PRINT),
                label(tr("ZombieBuddy를 바탕으로 만든 독립 프로젝트입니다.",
                        "An independent project based on ZombieBuddy."), 15, PRINT),
                section("ZombieBuddy  ·  MIT"),
                label(tr("원작  ·  Andrey “Zed” Zaikin과 기여자들",
                        "Original work by Andrey “Zed” Zaikin and contributors"), 15, PRINT),
                label("Copyright (c) 2025 Andrey \"Zed\" Zaikin", 14, MUTE));
    }

    record Backup(String id) {
        public String toString() {
            var scope = id.endsWith("-settings") ? tr("설정만", "Settings only") : tr("월드와 설정", "Worlds and settings");
            return new java.text.SimpleDateFormat("yyyy-MM-dd  HH:mm:ss")
                    .format(new Date(Long.parseLong(id.substring(0, 16)) / 1000)) + "  ·  " + scope;
        }
    }

    static List<Backup> backups(Path folder) throws IOException {
        if (Files.notExists(folder, NOFOLLOW_LINKS)) return List.of();
        if (!Files.isDirectory(folder, NOFOLLOW_LINKS)) throw new IOException("backup folder");
        try (var files = Files.list(folder)) {
            return files.filter(p -> Files.isDirectory(p, NOFOLLOW_LINKS))
                    .map(p -> p.getFileName().toString()).filter(s -> s.matches("[0-9]{16}(-settings)?"))
                    .sorted(Comparator.reverseOrder()).map(Backup::new).toList();
        }
    }

    void chooseBackup() {
        List<Backup> items;
        try { items = backups(profile.base().resolve("backups")); }
        catch (IOException | UncheckedIOException e) {
            error(tr("백업 폴더를 열 수 없습니다.", "Could not open the backup folder."));
            return;
        }
        if (items.isEmpty()) {
            error(tr("아직 백업이 없습니다.", "No backups yet."));
            return;
        }
        var list = new Setting(items.stream().map(Backup::toString).toList(),0);
        if (ask(tr("백업 복원", "Restore backup"), tr("복원","Restore"), tr("취소","Cancel"),
                label(tr("선택한 백업에 표시된 항목만 복원합니다.", "Restore only the data listed in the selected backup."),15,PRINT),
                list,label(tr("복원할 항목의 현재 상태도 백업합니다.", "The affected data will be backed up first."),14,MUTE)))
            saveData(frame, List.of("restore", items.get(list.index).id()));
    }

    record World(Path path, long saved) {}

    static List<World> worlds(Path source) throws IOException {
        Path saves = source.resolve("Saves");
        if (!Files.isDirectory(source, NOFOLLOW_LINKS) || !Files.isDirectory(saves, NOFOLLOW_LINKS)) return List.of();
        List<World> found = new ArrayList<>();
        for (String mode : List.of("Apocalypse", "Sandbox", "Builder", "Survivor", "Outbreak", "Rising", "Challenge")) {
            Path dir = saves.resolve(mode);
            if (!Files.isDirectory(dir, NOFOLLOW_LINKS)) continue;
            try (var entries = Files.newDirectoryStream(dir)) {
                for (Path world : entries) {
                    Path players = world.resolve("players.db");
                    if (world.getFileName().toString().startsWith(".") || !Files.isDirectory(world, NOFOLLOW_LINKS)
                            || !Files.isRegularFile(players, NOFOLLOW_LINKS)
                            || !Files.isRegularFile(world.resolve("map_ver.bin"), NOFOLLOW_LINKS)) continue;
                    found.add(new World(saves.relativize(world), Files.getLastModifiedTime(players, NOFOLLOW_LINKS).toMillis()));
                }
            }
        }
        found.sort(Comparator.comparingLong(World::saved).reversed().thenComparing(World::path));
        return found;
    }

    static JDialog dataDialog(Component owner, String title) {
        var parent = owner instanceof Window w ? w : SwingUtilities.getWindowAncestor(owner);
        var dialog = new JDialog(parent, title, Dialog.ModalityType.APPLICATION_MODAL);
        dialog.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
        dialog.setResizable(false);
        return dialog;
    }

    static void tick(Graphics g, int x, int y, boolean on) {
        g.setColor(on ? RED : MUTE);
        g.drawRect(x,y,14,14);
        if (on) {
            for (int i=0;i<5;i++) g.fillRect(x+2+i, y+6+i, 3, 3);
            for (int i=0;i<12;i++) g.fillRect(x+6+i, y+10-i, 3, 3);
        }
    }

    static JCheckBox toggle(String text, boolean on) {
        var box = new JCheckBox(text, on);
        box.setUI(new BasicButtonUI());
        box.setOpaque(false);
        box.setForeground(PRINT);
        box.setFont(new Font(Font.DIALOG, Font.PLAIN, 15));
        box.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
        box.setIconTextGap(10);
        box.setHorizontalAlignment(SwingConstants.LEFT);
        box.setBorder(new EmptyBorder(6, 1, 6, 1));
        box.setIcon(new Icon() {
            public int getIconWidth() {return 18;}
            public int getIconHeight() {return 18;}
            public void paintIcon(Component c, Graphics g, int x, int y) {
                tick(g, x, y+1, box.isSelected());
                if (box.isFocusOwner()) g.drawLine(x,y+18,x+15,y+18);
            }
        });
        return box;
    }

    static JScrollPane scroll(Component c) {
        var scroll = new JScrollPane(c, JScrollPane.VERTICAL_SCROLLBAR_ALWAYS, JScrollPane.HORIZONTAL_SCROLLBAR_NEVER);
        scroll.setBorder(null);
        scroll.getViewport().setBackground(PAPER);
        var scrollbar = scroll.getVerticalScrollBar();
        scrollbar.setPreferredSize(new Dimension(11, 0));
        scrollbar.setUI(new javax.swing.plaf.basic.BasicScrollBarUI() {
            protected JButton createDecreaseButton(int dir) { return hidden(); }
            protected JButton createIncreaseButton(int dir) { return hidden(); }
            JButton hidden() { var b = new JButton(); b.setPreferredSize(new Dimension()); return b; }
            protected void paintTrack(Graphics g, JComponent c, Rectangle r) {
                g.setColor(PAPER);
                g.fillRect(r.x,r.y,r.width,r.height);
            }
            protected void paintThumb(Graphics g, JComponent c, Rectangle r) {
                g.setColor(isThumbRollover() ? RED : MUTE);
                g.fillRect(r.x+5,r.y,6,r.height);
            }
        });
        return scroll;
    }

    record Item(Path path, String detail, String stamp) {}

    // One reusable renderer. Never pass a mod name to Swing's HTML renderer.
    static final class Picker extends JList<Item> {
        final Set<Path> checked = new LinkedHashSet<>();
        Runnable changed = () -> {};
        String empty = tr("검색 결과가 없습니다.", "No matches.");
        int hover = -1;

        Picker() {
            setBackground(PAPER);
            setFixedCellWidth(630);
            setFixedCellHeight(34);
            setSelectionMode(ListSelectionModel.SINGLE_SELECTION);
            var name = new JLabel() {
                Item item;
                boolean on, highlighted;
                {
                    putClientProperty("html.disable", true);
                    setFont(new Font(Font.DIALOG, Font.PLAIN, 15));
                }
                Component render(Item value, int index) {
                    item = value;
                    on = checked.contains(value.path);
                    highlighted = index == hover || (Picker.this.hasFocus() && isSelectedIndex(index));
                    setText(displayName(value.path));
                    setForeground(on ? RED : PRINT);
                    setBorder(new EmptyBorder(0, 36, 0, value.stamp.isEmpty() ? 158 : 270));
                    return this;
                }
                protected void paintComponent(Graphics g) {
                    int w = getWidth(), h = getHeight();
                    if (highlighted || on) {
                        g.setColor(highlighted ? new Color(0xdecfa8) : new Color(0xf1dab0));
                        g.fillRect(0,0,w,h);
                    }
                    g.setColor(RULE);
                    g.drawLine(0,h-1,w,h-1);
                    tick(g,8,h/2-8,on);
                    super.paintComponent(g);
                    g.setColor(MUTE);
                    g.setFont(new Font(Font.DIALOG, Font.PLAIN, 13));
                    if (item.stamp.isEmpty()) {
                        g.setFont(new Font(Font.MONOSPACED, Font.PLAIN, 13));
                        g.clipRect(w-158,0,158,h);
                        g.drawString(item.detail, w-12-g.getFontMetrics().stringWidth(item.detail), h/2+5);
                    } else {
                        g.drawString(item.detail, w-253, h/2+5);
                        g.setFont(new Font(Font.MONOSPACED, Font.PLAIN, 13));
                        g.drawString(item.stamp, w-146, h/2+5);
                    }
                }
            };
            setCellRenderer((list,value,index,selected,focus) -> name.render(value,index));
            var mouse = new MouseAdapter() {
                public void mousePressed(MouseEvent e) {
                    if (SwingUtilities.isLeftMouseButton(e) && e.getClickCount()==1) flip(at(e));
                }
                public void mouseMoved(MouseEvent e) {
                    int i=at(e);
                    if (hover != i) { hover = i; repaint(); }
                }
                public void mouseExited(MouseEvent e) { hover = -1; repaint(); }
            };
            addMouseListener(mouse);
            addMouseMotionListener(mouse);
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            ToolTipManager.sharedInstance().registerComponent(this);
            for (int key : new int[]{KeyEvent.VK_SPACE, KeyEvent.VK_ENTER})
                registerKeyboardAction(e -> flip(getSelectedIndex()), KeyStroke.getKeyStroke(key,0), WHEN_FOCUSED);
        }

        public boolean getScrollableTracksViewportWidth() { return true; }

        int at(MouseEvent e) {
            int i = locationToIndex(e.getPoint());
            return i >= 0 && getCellBounds(i,i).contains(e.getPoint()) ? i : -1;
        }

        public String getToolTipText(MouseEvent e) {
            int i = at(e);
            return i < 0 ? null : "  " + getModel().getElementAt(i).path;
        }

        void flip(int index) {
            if (index < 0) return;
            Path path = getModel().getElementAt(index).path;
            if (!checked.remove(path)) checked.add(path);
            changed.run();
            repaint();
        }

        protected void paintComponent(Graphics g) {
            super.paintComponent(g);
            if (getModel().getSize()==0) {
                g.setColor(MUTE);
                g.setFont(new Font(Font.DIALOG,Font.PLAIN,15));
                g.drawString(empty,(getWidth()-g.getFontMetrics().stringWidth(empty))/2,getHeight()/2);
            }
        }
    }

    static String modeName(Path path) {
        String mode = path.getParent().toString();
        if (!Locale.getDefault().getLanguage().equals("ko")) return mode;
        return switch(mode) {
            case "Sandbox" -> "샌드박스";
            case "Survivor" -> "생존자";
            case "Builder" -> "건축가";
            case "Apocalypse" -> "세상의 종말";
            case "Challenge" -> "도전";
            case "Outbreak" -> "대유행";
            case "Rising" -> "재건";
            default -> mode;
        };
    }

    JButton importSettings() {
        return button(tr("게임 설정 가져오기", "Import settings"), () -> saveData(frame, List.of("import", "settings")));
    }

    void chooseImport() {
        List<World> items;
        try { items = worlds(CONFIG.getParent().resolveSibling("Zomboid")); }
        catch (IOException | DirectoryIteratorException e) {
            error(tr("기존 월드 목록을 읽을 수 없습니다.", "Could not list your worlds."));
            return;
        }
        var list = new Picker();
        list.empty = tr("가져올 싱글 월드가 없습니다.", "No single-player worlds found.");
        var date = new java.text.SimpleDateFormat("yyyy.MM.dd HH:mm");
        list.setListData(items.stream().map(w ->
                new Item(w.path, modeName(w.path), date.format(new Date(w.saved)))).toArray(Item[]::new));
        if (!items.isEmpty()) list.setSelectedIndex(0);
        var all = link("", null);
        var count = label("", 14, MUTE);
        var submit = primary(tr("월드 가져오기", "Import worlds"), () -> {
            var args = new ArrayList<>(List.of("import", "worlds"));
            for (var path : list.checked) args.add(path.toString().replace(File.separatorChar, '/'));
            saveData(frame, args);
        });
        list.changed = () -> {
            int n = list.checked.size();
            all.setText(n == items.size() ? tr("전체 해제", "Clear all") : tr("전체 선택", "Select all"));
            count.setText(n == 0 ? "" : tr(n + "개 선택", n + " selected"));
            submit.setEnabled(n > 0);
        };
        all.setVisible(!items.isEmpty());
        all.addActionListener(e -> {
            if (list.checked.size() == items.size()) list.checked.clear();
            else for (var w : items) list.checked.add(w.path);
            list.changed.run();
            list.repaint();
        });
        list.changed.run();
        var body = group(new BorderLayout(0,9));
        var columns = group(new BorderLayout());
        columns.setBorder(new EmptyBorder(0,36,0,12));
        columns.add(label(tr("월드","World"),13,MUTE));
        var right = group(new BorderLayout());
        right.setPreferredSize(new Dimension(253,20));
        right.add(label(tr("게임 모드","Game mode"),13,MUTE));
        var when = label(tr("마지막 저장","Last saved"),13,MUTE);
        when.setPreferredSize(new Dimension(146,20));
        right.add(when,BorderLayout.EAST);
        columns.add(right, BorderLayout.EAST);
        body.add(columns,BorderLayout.NORTH);
        body.add(scroll(list));
        var details = group(new BorderLayout(0,7));
        details.add(row(importSettings(), label(tr("키 설정, 음량, 화면, 모드 옵션을 교체합니다.", "Replaces controls, volume, display and mod options."),13,MUTE), Box.createHorizontalGlue()));
        details.add(label(tr("게임 종료 후 가져오세요. 설정 가져오기는 설정만 백업합니다.",
                "Close the game first. Importing settings backs up settings only."),13,MUTE),BorderLayout.SOUTH);
        body.add(details, BorderLayout.SOUTH);
        page(tr("세이브 가져오기","Import saves"), all, body, actions(submit,count));
        list.requestFocusInWindow();
    }

    record Progress(String label, int percent) {
        static Progress parse(String line) {
            if (!line.startsWith("ZG_PROGRESS ")) return null;
            String[] parts = line.split(" ", -1);
            if (parts.length != 3 || !parts[2].matches("[0-9]{1,2}")) return null;
            String label = switch (parts[1]) {
                case "profile" -> tr("기존 월드와 설정 복사 중", "Copying current worlds and settings");
                case "settings-backup" -> tr("기존 설정 백업 중", "Backing up current settings");
                case "settings" -> tr("설정 가져오는 중", "Importing settings");
                case "worlds" -> tr("선택한 월드 복사 중", "Copying selected worlds");
                case "backup" -> tr("가져오기 전 상태 백업 중", "Backing up your previous data");
                case "finish" -> tr("저장 마무리 중", "Finishing up");
                default -> null;
            };
            return label == null ? null : new Progress(label, Integer.parseInt(parts[2]));
        }
    }

    void saveData(Component owner, List<String> args) {
        runTask(owner, profile, args);
    }

    boolean runTask(Component owner, Profile target, List<String> args) {
        boolean installing = args.getFirst().equals("install-mods") || args.getFirst().equals("copy-mods");
        boolean[] completed = {false};
        var busy = dataDialog(owner, "ZombieGuard");
        busy.setDefaultCloseOperation(WindowConstants.DO_NOTHING_ON_CLOSE);
        var title = label(switch (args.getFirst()) {
            case "copy-profile" -> tr("프로필 복사 중", "Copying profile");
            case "delete-profile" -> tr("프로필 삭제 중", "Deleting profile");
            case "rename-profile" -> tr("이름 변경 중", "Renaming profile");
            case "remove-step" -> tr("설치 제거 중", "Removing installation");
            case "shell" -> tr("게임 사본에서 셸 실행 및 검사 중", "Running shell on a private copy");
            case "install-script" -> tr("격리된 설치 환경에서 검사 중", "Checking sandboxed installation");
            case "reset-environment" -> tr("설치 환경 초기화 중", "Resetting installation");
            case "install-mods", "copy-mods" -> tr("모드 복사 및 검사 중", "Copying and scanning mods");
            case "import" -> args.get(1).equals("settings") ? tr("설정 가져오는 중", "Importing settings") : tr("월드 가져오는 중", "Importing worlds");
            case "restore" -> tr("복원 중", "Restoring");
            default -> tr("백업 중", "Backing up");
        }, 21, PRINT);
        var percent = label("", 20, RED);
        var bar = new JProgressBar(0, 100);
        bar.setUI(new javax.swing.plaf.basic.BasicProgressBarUI());
        bar.setForeground(RED);
        bar.setBackground(BOARD);
        bar.setBorderPainted(false);
        bar.setPreferredSize(new Dimension(476, 12));
        bar.setIndeterminate(true);
        var status = label(tr("파일 확인 중…", "Checking files…"), 14, MUTE);
        var panel = new JPanel(new BorderLayout(0, 16));
        panel.setBackground(PAPER);
        panel.setBorder(new EmptyBorder(26, 28, 26, 28));
        panel.add(row(title, Box.createHorizontalGlue(), percent), BorderLayout.NORTH);
        panel.add(bar);
        panel.add(status, BorderLayout.SOUTH);
        busy.setContentPane(panel);
        busy.pack();
        busy.setLocationRelativeTo(owner);
        Thread.ofPlatform().start(() -> {
            String result;
            StringBuilder output = new StringBuilder();
            boolean success = false;
            try {
                var task = new ProcessBuilder(target.command(executable));
                task.command().addAll(args);
                if (List.of("install-script", "shell", "remove-step").contains(args.getFirst())
                        || (args.getFirst().equals("copy-profile") && args.contains("environment"))) {
                    String version = target.options().version;
                    if (!version.isEmpty()) task.environment().put("SZB_GAME_DIR",
                            versionRoot(common.resolve("ProjectZomboid-" + version)).toString());
                }
                var child = task.redirectErrorStream(true).start();
                try (var in = child.inputReader(StandardCharsets.UTF_8)) {
                    for (String line; (line = in.readLine()) != null;) {
                        var progress = args.getFirst().equals("shell") ? null : Progress.parse(line);
                        if (progress == null) {
                            if (output.length() < 8192) output.append(line).append('\n');
                        } else SwingUtilities.invokeLater(() -> {
                            bar.setIndeterminate(false);
                            bar.setValue(progress.percent);
                            percent.setText(progress.percent + "%");
                            status.setText(progress.label);
                        });
                    }
                }
                success = child.waitFor() == 0;
                String reason = output.toString();
                if (installing) result = success ? "" : failure(reason, true);
                else if (success)
                    result = switch (args.getFirst()) {
                        case "import" -> args.size() == 2 ? tr("설정을 가져왔습니다.", "Settings imported.")
                                : tr("가져왔습니다. 게임의 불러오기에서 월드를 선택하세요.",
                                     "Imported. Choose your world from Load in the game.");
                        case "delete-profile", "rename-profile" -> "";
                        case "remove-step" -> tr("설치를 제거했습니다.", "Installation removed.");
                        case "shell" -> tr("셸 실행이 끝났습니다.", "Shell completed.");
                        case "install-script" -> tr("이 프로필에만 설치했습니다.", "Installed for this profile.");
                        case "reset-environment" -> tr("설치 환경을 초기화했습니다.", "Installation reset.");
                        case "copy-profile" -> "";
                        case "restore" -> tr("복원했습니다. 직전 상태는 최신 백업에 있습니다.", "Restored. The newest backup holds your previous data.");
                        default -> tr("월드와 설정을 백업했습니다.", "Worlds and settings backed up.");
                    };
                else if (reason.contains("profile in use")) result = tr("게임을 먼저 종료하세요.", "Quit the game first.");
                else if (reason.contains("profile game version changed")) result = failure(reason, false);
                else if (args.getFirst().equals("install-script") && !reason.contains("profile in use")) {
                    var match = java.util.regex.Pattern.compile("installer rejected: line ([0-9]+)").matcher(reason);
                    result = match.find() ? tr(match.group(1)+"행을 처리하지 못해 설치를 취소했습니다.",
                            "Installation cancelled at line "+match.group(1)+".")
                            : tr("설치 파일이나 옵션을 확인하세요. 기존 설치는 유지됩니다.", "Check installer files and options. Previous installation preserved.");
                }
                else if (args.getFirst().equals("shell")) result = tr("셸 변경 내용을 적용하지 않았습니다.", "Shell changes were discarded.");
                else if (args.getFirst().equals("remove-step")) result = tr("이후 설치와의 의존성을 확인하세요.", "Check dependent installations.");
                else if (reason.contains("no local settings")) result = tr("기존 설정을 찾을 수 없습니다.", "No existing settings found.");
                else if (reason.contains("unexpected world file")) result = tr("지원하지 않는 파일이 있어 가져오지 않았습니다.", "This world contains unsupported files. Nothing was imported.");
                else if (reason.contains("profile rollback pending")) result = tr("파일을 사용하는 앱을 닫고 다시 시도하세요. 이전 데이터는 profile.previous에 있습니다.",
                        "Close apps using these files and retry. Previous data is in profile.previous.");
                else if (reason.contains("damaged backup")) result = tr("손상된 백업입니다. 다른 날짜를 선택하세요.", "Damaged backup. Choose another date.");
                else result = tr("월드와 설정은 바뀌지 않았습니다. 남은 저장 공간과 파일을 확인하세요.",
                                 "Your data is unchanged. Check disk space and file permissions.");
            } catch (IOException | InterruptedException e) {
                if (e instanceof InterruptedException) Thread.currentThread().interrupt();
                result = tr("작업 결과를 확인할 수 없습니다.", "Could not confirm completion.");
            }
            String message = result;
            boolean ok = success;
            SwingUtilities.invokeLater(() -> {
                completed[0] = ok;
                if ((installing || List.of("copy-profile", "delete-profile", "rename-profile").contains(args.getFirst())) && ok) { busy.dispose(); return; }
                bar.setIndeterminate(false);
                bar.setVisible(ok);
                if (ok) bar.setValue(100);
                percent.setText(ok ? "100%" : "");
                title.setText(ok ? tr("완료", "Done") : tr("작업을 마치지 못했어요", "Could not finish"));
                status.setText(message);
                var done = button(tr("확인", "OK"), busy::dispose);
                if (ok && args.getFirst().equals("import") && args.get(1).equals("worlds"))
                    busy.addWindowListener(new WindowAdapter() {
                        public void windowClosed(WindowEvent e) { showHome(); }
                    });
                done.setForeground(TEXT);
                done.setBackground(RED);
                var footer = new JPanel(new BorderLayout(0,18));
                footer.setOpaque(false);
                footer.add(status, BorderLayout.NORTH);
                if (args.getFirst().equals("shell") && !output.isEmpty()) {
                    var log = new JTextArea(output.toString(), 9, 56);
                    log.setEditable(false);
                    log.setLineWrap(true);
                    log.setCaretPosition(0);
                    footer.add(new JScrollPane(log));
                }
                footer.add(row(done, Box.createHorizontalGlue()), BorderLayout.SOUTH);
                panel.add(footer, BorderLayout.SOUTH);
                busy.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
                busy.getRootPane().setDefaultButton(done);
                busy.pack();
            });
        });
        busy.setVisible(true);
        return completed[0];
    }

    // Only enumerate folder names on request. No mod metadata, images or code on the host.
    static List<Path> installed(Path workshop) throws IOException {
        if (!Files.isDirectory(workshop, NOFOLLOW_LINKS)) return List.of();
        try (var paths = Files.walk(workshop, 3)) {
            return paths.filter(p -> workshop.relativize(p).getNameCount() == 3
                    && p.getParent().endsWith("mods") && Files.isDirectory(p, NOFOLLOW_LINKS)
                    && !p.getFileName().toString().equalsIgnoreCase("ZombieBuddy"))
                    .sorted(Comparator.comparing(p -> p.getFileName().toString(), String.CASE_INSENSITIVE_ORDER))
                    .toList();
        }
    }

    static String displayName(Path path) {
        return path.getFileName().toString().replaceAll("[\\p{Cc}\\p{Cf}]", "");
    }

    static String searchKey(String text) {
        return java.text.Normalizer.normalize(text, java.text.Normalizer.Form.NFC)
                .toLowerCase(Locale.ROOT).replaceAll("[\\s_\\-]+", "");
    }

    static String source(Path path, Path workshop) {
        return path.startsWith(workshop) && path.getNameCount() == workshop.getNameCount()+3
                ? "#" + displayName(path.getParent().getParent()) : tr("내 폴더", "Local folder");
    }

    void installer() {
        boolean windows = File.separatorChar == '\\';
        String shell = windows ? "CMD" : "Bash";
        var action = new JComboBox<>(new String[]{
                tr("제한 모드로 파일 설치", "Install file in restricted mode"),
                tr("스크립트 또는 설치 순서 파일 실행 · ", "Run script or recipe · ") + shell,
                tr("명령 직접 입력 · ", "Enter commands · ") + shell,
                tr("설치 내역 및 개별 제거", "Installation history and removal"),
                tr("게임 사본 초기화", "Reset game copy")});
        if (LPAC) {
            action.removeItemAt(2);
            action.removeItemAt(1);
        }
        if (!ask(tr("설치 셸 · ", "Install shell · ") + profile.name, tr("계속", "Continue"), tr("취소","Cancel"),
                action, label(tr("처음 실행할 때 게임 사본을 만듭니다. 여유 공간을 확인하세요.",
                        "The first run copies game files. Check available disk space."),14,MUTE),
                label(LPAC ? tr("AppContainer에서는 제한 모드만 사용할 수 있습니다.", "Only restricted installation is available in AppContainer.") :
                        tr("셸은 임시 사본에서 실행됩니다. 네트워크와 세이브는 차단됩니다.",
                        "Shell sessions use a disposable copy without network or save access."),14,MUTE))) return;
        int selected = action.getSelectedIndex();
        switch (LPAC && selected > 0 ? selected + 2 : selected) {
            case 0, 1 -> installFile(action.getSelectedIndex() == 1, windows);
            case 2 -> shellCommands(shell, windows);
            case 3 -> history();
            case 4 -> {
                if (confirm(tr("게임 사본 초기화", "Reset game copy"),
                        tr("모든 셸 설치와 현재 게임 사본을 지울까요?", "Clear all script installations and the current game copy?"),
                        tr("다음 실행에 새로 복사합니다. 일반 모드와 세이브는 유지됩니다.",
                           "The next launch rebuilds the copy. Regular mods and saves stay."),
                        tr("초기화", "Reset"))) runTask(frame, profile, List.of("reset-environment"));
            }
        }
    }

    void installFile(boolean shell, boolean windows) {
        var chooser = new JFileChooser();
        chooser.setAcceptAllFileFilterUsed(false);
        String[] extensions = !shell ? new String[]{"sh","command","bat","cmd"}
                : windows ? new String[]{"bat","cmd","zg"} : new String[]{"sh","command","zg"};
        chooser.setFileFilter(new javax.swing.filechooser.FileNameExtensionFilter(
                String.join(", ", extensions), extensions));
        if (chooser.showOpenDialog(frame) != JFileChooser.APPROVE_OPTION) return;
        Path file = chooser.getSelectedFile().toPath();
        var selected = field(file.toString(), 32);
        selected.setEditable(false);
        selected.setCaretPosition(selected.getText().length());
        if (ask(tr("설치 셸 · ", "Install shell · ") + profile.name, tr("설치", "Install"), tr("취소","Cancel"),
                label(tr("폴더 전체를 복사합니다. 모드 전용 폴더인지 확인하세요.",
                        "The entire folder will be copied. Choose a dedicated mod folder."),15,PRINT),
                selected,
                label(shell ? tr("실제 셸을 실행합니다. 이 프로필의 게임 파일을 바꿀 수 있습니다.",
                        "Runs a system shell that can change this profile’s game files.") :
                        tr("제한 모드는 mkdir, cp/copy, echo만 지원합니다.",
                        "Restricted mode supports mkdir, cp/copy and echo."),14,MUTE)))
            runTask(frame, profile, List.of(shell ? "shell" : "install-script", file.toString()));
    }

    void shellCommands(String shell, boolean windows) {
        var text = new JTextArea(12, 55);
        text.setFont(new Font(Font.MONOSPACED, Font.PLAIN, 14));
        if (!ask(shell + " · " + profile.name, tr("실행", "Run"), tr("취소","Cancel"),
                label(tr("게임 폴더에서 한 번에 실행합니다. 대화형 입력은 지원하지 않습니다.",
                         "Runs once in the game directory. No interactive input."),14,MUTE),
                new JScrollPane(text)) || text.getText().isBlank()) return;
        try {
            var dir = Files.createTempDirectory("zg-commands-");
            var file = dir.resolve(windows ? "commands.cmd" : "commands.sh");
            try {
                Files.writeString(file, text.getText() + System.lineSeparator(), StandardOpenOption.CREATE_NEW);
                runTask(frame, profile, List.of("shell", file.toString()));
            } finally { Files.deleteIfExists(file); Files.deleteIfExists(dir); }
        } catch (IOException ex) { error(tr("명령 파일을 처리할 수 없습니다.", "Could not prepare shell commands.")); }
    }

    void history() {
        Path steps = profile.base().resolve("environment/steps");
        var names = new JComboBox<String>();
        try {
            for (int i = 0; i < 1000; i++) {
                var dir = steps.resolve(String.format(Locale.ROOT, "%04d", i));
                if (!Files.isDirectory(dir, NOFOLLOW_LINKS)) break;
                names.addItem((i+1) + ". " + Profile.read(dir.resolve("name.txt"), 255) + "  ·  "
                        + Profile.read(dir.resolve("sha256"), 64).substring(0, 12));
            }
        } catch (IOException | IndexOutOfBoundsException e) {
            error(tr("설치 내역을 읽을 수 없습니다.", "Cannot read installation history.")); return;
        }
        if (names.getItemCount() == 0) {
            ask(tr("개별 설치 내역이 없습니다.", "No individual installations."), tr("확인","OK"), null,
                label(tr("이전 버전의 설치는 게임 사본 초기화로 지울 수 있습니다.",
                         "Reset the game copy to clear legacy installations."),14,MUTE)); return;
        }
        names.setPrototypeDisplayValue("0".repeat(45));
        if (ask(tr("설치 내역", "Installation history"), tr("선택 항목 제거", "Remove selected"), tr("닫기","Close"),
                names, label(tr("이후 설치가 같은 파일을 바꿨다면 나중에 설치한 내용이 남습니다.",
                              "Later changes to the same file stay in place."),14,MUTE)))
            runTask(frame, profile, List.of("remove-step", Integer.toString(names.getSelectedIndex())));
    }

    void chooseMods() {
        var paths = new LinkedHashSet<>(options.selected);
        try { paths.addAll(installed(workshop)); }
        catch (IOException | UncheckedIOException e) {
            error(tr("구독 목록을 열 수 없습니다.", "Could not read your subscriptions."));
            return;
        }
        var list = new Picker();
        list.checked.addAll(options.selected);
        var search = field("", 12);
        var selected = toggle(tr("선택만 보기", "Selected only"), false);
        var count = label("", 14, MUTE);
        var matches = label("", 13, MUTE);
        Runnable filter = () -> {
            var query = searchKey(search.getText());
            var rows = paths.stream().filter(p -> !selected.isSelected() || list.checked.contains(p))
                    .filter(p -> query.isEmpty() || searchKey(displayName(p)).contains(query) || source(p,workshop).contains(query))
                    .map(p -> new Item(p, source(p,workshop), "")).toArray(Item[]::new);
            list.empty = paths.isEmpty() ? tr("설치된 모드가 없습니다.", "No installed mods.")
                    : selected.isSelected() && list.checked.isEmpty() ? tr("선택한 모드가 없습니다.", "No mods selected.")
                    : tr("검색 결과가 없습니다.", "No matches.");
            int index = list.isFocusOwner() ? list.getSelectedIndex() : 0;
            list.setListData(rows);
            if (rows.length > 0) {
                list.setSelectedIndex(Math.clamp(index,0,rows.length-1));
                list.ensureIndexIsVisible(list.getSelectedIndex());
            }
            matches.setText(rows.length + " / " + paths.size());
            count.setText(tr(list.checked.size()+"개 선택",list.checked.size()+" selected"));
        };
        list.changed = () -> {
            if (selected.isSelected()) filter.run();
            else count.setText(tr(list.checked.size()+"개 선택",list.checked.size()+" selected"));
        };
        search.getDocument().addDocumentListener(new javax.swing.event.DocumentListener() {
            public void insertUpdate(javax.swing.event.DocumentEvent e) { filter.run(); }
            public void removeUpdate(javax.swing.event.DocumentEvent e) { filter.run(); }
            public void changedUpdate(javax.swing.event.DocumentEvent e) { filter.run(); }
        });
        search.registerKeyboardAction(e -> list.requestFocusInWindow(),KeyStroke.getKeyStroke(KeyEvent.VK_DOWN,0),JComponent.WHEN_FOCUSED);
        search.addActionListener(e -> list.flip(list.getSelectedIndex()));
        selected.addActionListener(e -> filter.run());
        filter.run();
        var add = link(tr("+ 폴더 추가", "+ Add folder"), () -> {
            JFileChooser chooser = new JFileChooser();
            chooser.setFileSelectionMode(JFileChooser.DIRECTORIES_ONLY);
            if (chooser.showOpenDialog(frame) != JFileChooser.APPROVE_OPTION) return;
            Path path = chooser.getSelectedFile().toPath().toAbsolutePath();
            if (path.getParent() == null || !Files.isDirectory(path, NOFOLLOW_LINKS)) return;
            paths.addFirst(path);
            list.checked.add(path);
            search.setText("");
            filter.run();
            list.setSelectedIndex(0);
            list.ensureIndexIsVisible(0);
        });
        var clear = link(profile.named() ? tr("모두 제거","Remove all") : tr("모드 선택 초기화","Clear mod selection"), () -> {
            if (profile.named()) {
                if (confirm(tr("모드 제거","Remove mods"),
                        tr("이 프로필에서 설치한 모드를 모두 제거할까요?", "Remove all mods installed in this profile?"),
                        tr("세이브와 구독은 유지됩니다.", "Your saves and subscriptions will stay."),
                        tr("모두 제거","Remove all")) && install(profile, List.of())) switchProfile(profile);
                return;
            }
            if (!confirm(tr("모드 선택 초기화", "Clear mod selection"),
                    tr("싱글과 멀티에서 켠 모드를 모두 끌까요?", "Turn off mods for solo and multiplayer?"),
                    tr("세이브와 구독은 유지됩니다.", "Your saves and subscriptions will stay."),
                    tr("모두 끄기", "Turn off all"))) return;
            try {
                var command = profile.command(executable);
                command.add("clear-mods");
                if (new ProcessBuilder(command).start().waitFor() != 0) throw new IOException();
                save(options.withMods(List.of()));
            } catch (InterruptedException ex) {
                Thread.currentThread().interrupt();
            } catch (IOException ex) {
                error(tr("게임을 종료한 후 다시 시도하세요.", "Close the game and try again."));
            }
        });
        var body = group(new BorderLayout(0,10));
        var toolbar = row(label(tr("이름 또는 번호","Name or ID"),14,PRINT), search, matches, Box.createHorizontalGlue(), selected);
        body.add(toolbar, BorderLayout.NORTH);
        body.add(scroll(list));
        body.add(label(profile.named() ? tr("선택한 모드와 필요한 의존성을 함께 설치하세요. 선택을 해제하면 이 프로필에서 제거됩니다.",
                "Include dependencies. Unchecked mods are removed from this profile.") :
                tr("여기서 선택한 모드는 항상 켜집니다. 나머지는 게임 안에서 고르세요.",
                "Check mods to start with every time. You can choose the rest in the game."),14,MUTE), BorderLayout.SOUTH);
        var apply = primary(tr("적용","Apply"), () -> {
            if (!profile.named()) save(options.withMods(List.copyOf(list.checked)));
            else if (install(profile, list.checked)) switchProfile(profile);
        });
        var tools = row(add, clear);
        if (profile.named()) tools.add(link(tr("설치 셸", "Install shell"), this::installer));
        page(tr("모드","Mods"), tools, body, actions(apply,count));
        body.registerKeyboardAction(e -> { search.requestFocusInWindow(); search.selectAll(); },
                KeyStroke.getKeyStroke(KeyEvent.VK_F, Toolkit.getDefaultToolkit().getMenuShortcutKeyMaskEx()),
                JComponent.WHEN_IN_FOCUSED_WINDOW);
        search.requestFocusInWindow();
    }

    void error(String message) {
        ask("ZombieGuard", tr("확인","OK"), null, label(message,15,PRINT));
    }

    void stop() {
        Process current = session;
        if (!confirm(tr("강제 종료", "Force quit"),
                tr("게임이 멈춰서 강제로 종료할까요?", "Is the game stuck? Force quit now?"),
                tr("진행 상황을 저장하려면 게임 메뉴에서 종료하세요.", "Quit from the game menu to save your progress."),
                tr("강제 종료","Force quit")) || current != session) return;
        try {
            current.getOutputStream().close();
            play.setEnabled(false);
            play.setText(tr("종료 중…", "Quitting…"));
        } catch (IOException e) { error(tr("게임에서 직접 종료해 주세요.", "Please quit from the game.")); }
    }

    void join() {
        var address = field(lastServer, 24);
        if (!ask(multiplayer.getText(),tr("실행","Play"),tr("취소","Cancel"),
                label(tr("서버 IP   예) 192.168.1.10 또는 192.168.1.10:16262",
                        "Server IP   e.g. 192.168.1.10 or 192.168.1.10:16262"),15,PRINT), address,
                label(tr("게임의 서버 목록에서 이 주소를 선택하세요.", "Select this address from the in-game server list."),14,MUTE),
                label(tr("모드도 이 서버에 데이터를 보낼 수 있습니다.", "Mods can also send data to this server."),14,RED))) return;
        lastServer = address.getText().strip();
        start(lastServer);
    }

    void previewCopy() {
        String text = pendingCopy;
        if (text == null) return;
        var preview = new JTextArea(text, 15, 60);
        preview.setEditable(false);
        preview.setLineWrap(true);
        preview.setCaretPosition(0);
        var cancel = tr("취소", "Cancel");
        if (JOptionPane.showOptionDialog(frame, new JScrollPane(preview),
                tr("게임에서 보낸 텍스트를 확인하세요", "Review text from the game"),
                JOptionPane.OK_CANCEL_OPTION, JOptionPane.PLAIN_MESSAGE, null,
                new Object[]{tr("복사", "Copy"), cancel}, cancel) != 0) return;
        try {
            Toolkit.getDefaultToolkit().getSystemClipboard().setContents(
                new java.awt.datatransfer.StringSelection(text), null);
        } catch (IllegalStateException e) {
            error(tr("클립보드가 사용 중입니다. 다시 시도하세요.", "Clipboard busy. Try again."));
        }
    }

    void start(String server) {
        profiles.setEnabled(false);
        play.setEnabled(false);
        multiplayer.setEnabled(false);
        settings.setEnabled(false);
        transfer.setText(tr("오류 복사", "Copy error"));
        transfer.setEnabled(false);
        mods.setEnabled(false);
        play.setText(tr("시작 중…", "Starting…"));
        frame.setDefaultCloseOperation(JFrame.DO_NOTHING_ON_CLOSE);
        Thread.ofPlatform().start(() -> {
            String problem = playGame(profile, options, executable, common, server, steam, child -> {
                SwingUtilities.invokeLater(() -> {
                    session = child;
                    play.setText(tr("강제 종료", "Force quit"));
                    play.setForeground(TEXT);
                    play.setBackground(new Color(0x993f3f));
                    play.setEnabled(true);
                });
            }, message -> SwingUtilities.invokeLater(() -> multiplayer.setText(message)), text ->
                    SwingUtilities.invokeLater(() -> {
                        pendingCopy = text;
                        transfer.setEnabled(true);
                    }));
            SwingUtilities.invokeLater(() -> {
                if (steam && problem == null) System.exit(0);
                idle();
                if (problem != null) error(problem);
            });
        });
    }

    // Steam and the Play button share the same settings, approval and save path.
    static String playGame(Profile profile, Options options, String exe, Path common, String server, boolean steam,
                           java.util.function.Consumer<Process> started, java.util.function.Consumer<String> progress,
                           java.util.function.Consumer<String> copy) {
        try {
            ProcessBuilder command = options.command(exe, common, server, profile);
            Process child = steam ? new SteamSession().start(command) : command.start();
            started.accept(child);
            byte[] detail;
            try (var in = new BufferedInputStream(child.getInputStream())) {
                detail = launchOutput(in, progress, copy);
            }
            int exit = child.waitFor();
            if (exit == 0 || exit == 130) return null;
            return failure(new String(detail, StandardCharsets.UTF_8), !options.selected.isEmpty());
        } catch (IOException | InterruptedException e) {
            if (e instanceof InterruptedException) Thread.currentThread().interrupt();
            return failure(e.toString(), !options.selected.isEmpty());
        }
    }

    // Keep diagnostics bounded and show only launcher-defined messages.
    static byte[] launchOutput(InputStream in, java.util.function.Consumer<String> progress,
                               java.util.function.Consumer<String> copy) throws IOException {
        var detail = new ByteArrayOutputStream();
        var line = new ByteArrayOutputStream();
        for (int ch; (ch = in.read()) != -1;) {
            if (ch != '\n' && line.size() < 43702) {
                line.write(ch);
                continue;
            }
            String text = line.toString(StandardCharsets.US_ASCII).stripTrailing();
            if (!text.startsWith("ZG_COPY ") && detail.size() < 8192) {
                detail.write(line.toByteArray(), 0, Math.min(8192 - detail.size(), line.size()));
                if (detail.size() < 8192) detail.write('\n');
            }
            line.reset();
            if (ch != '\n') {
                while ((ch = in.read()) != -1 && ch != '\n') {}
                continue;
            }
            if (text.startsWith("ZG_COPY ")) {
                try {
                    byte[] bytes = Base64.getDecoder().decode(text.substring(8));
                    if (bytes.length > 32768) continue;
                    String value = new String(bytes, StandardCharsets.UTF_8)
                        .replace("\r\n", "\n").replaceAll("[\\p{Cc}\\p{Cf}&&[^\\n\\t]]", "");
                    if (!value.isBlank()) copy.accept(value);
                } catch (IllegalArgumentException ignored) { /* malformed game data */ }
                continue;
            }
            if (text.equals("ZG_CACHE done")) progress.accept(tr("게임 시작 중…", "Starting game…"));
            else if (text.matches("ZG_CACHE [0-9]{1,9}"))
                progress.accept(tr("파일 준비 중 ", "Preparing files ") + text.substring(9));
        }
        if (detail.size() < 8192 && !line.toString(StandardCharsets.US_ASCII).startsWith("ZG_COPY "))
            detail.write(line.toByteArray(), 0, Math.min(8192 - detail.size(), line.size()));
        return detail.toByteArray();
    }

    static String failure(String reason, boolean hasMods) {
        var gameExit = java.util.regex.Pattern.compile("(?m)^ZG_GAME_EXIT (-?[0-9]{1,10})$").matcher(reason);
        if (gameExit.find())
            return tr("게임 프로세스가 종료되었습니다. 종료 코드 ", "Game process exited with code ") + gameExit.group(1)
                    + "\n" + tr("PowerShell에서 시작 검사 실행", "Run the startup check in PowerShell")
                    + "\n.\\ZombieGuard.exe play-smoke 2>&1 | Out-String";
        if (reason.contains("Windows offline only"))
            return tr("AppContainer에서는 오프라인 게임과 제한 모드 설치만 가능합니다.",
                    "AppContainer supports offline play and restricted installation only.");
        if (reason.contains("Windows AppContainer sandbox self-test failed") && reason.contains("0xC0000142"))
            return tr("격리 검사기에서 Windows DLL 초기화에 실패했습니다. 게임을 시작하지 않았습니다.",
                    "Windows DLL initialization failed in the sandbox check. Game not started.") + " (0xC0000142)";
        var stage = java.util.regex.Pattern.compile(
                "Windows AppContainer launch: ([A-Za-z0-9(): ]{1,100}Win32 error [0-9]{1,10})").matcher(reason);
        if (stage.find())
            return tr("AppContainer 격리 검사 실패로 실행을 차단했습니다.", "Execution blocked: AppContainer isolation check failed.")
                    + "\n" + stage.group(1);
        if (reason.contains("Windows AppContainer") || (LPAC && reason.contains("sandbox self-test")))
            return tr("AppContainer 격리 실패로 차단했습니다. PowerShell에서 .\\ZombieGuard.exe ready를 실행하세요.",
                    "AppContainer isolation failed. Run .\\ZombieGuard.exe ready in PowerShell.");
        if (reason.contains("BLOCKED:"))
            return tr("격리 기능을 사용할 수 없어 실행을 차단했습니다.", "Launch blocked because sandboxing is unavailable.");
        if (reason.contains("mod storage limit"))
            return tr("모드를 준비할 공간이 부족합니다. 디스크 공간을 확보하거나 필요 없는 모드를 꺼 주세요.",
                    "Not enough space to prepare mods. Free up disk space or turn off unused mods.");
        if (reason.contains("too many mod entries"))
            return tr("선택한 모드에 파일이 너무 많습니다. 이 월드에 필요 없는 모드를 꺼 주세요.",
                    "Too many mod files. Turn off mods this world doesn't need.");
        if (reason.contains("changed since game start"))
            return tr("게임을 켠 뒤 모드 파일이 바뀌었습니다. 업데이트가 끝나면 다시 실행하세요.",
                    "Mod files changed while playing. Restart after updates finish.");
        if (reason.contains("cannot prepare selected mod"))
            return tr("선택한 모드를 불러오지 못했습니다. 앱의 모드 → 모드 선택 초기화에서 모두 끌 수 있습니다.",
                    "Could not load a selected mod. Use Mods → Clear mod selection in the app to turn them off.");
        if (reason.contains("invalid server address"))
            return tr("서버 IPv4 주소를 확인하세요. 포트는 16261 또는 16262만 사용할 수 있습니다.",
                     "Check the server IPv4 address. Use port 16261 or 16262.");
        if (reason.contains("cannot set up multiplayer"))
            return tr("서버 연결을 준비하지 못했습니다. 네트워크를 확인하세요.", "Couldn't set up multiplayer. Check your network.");
        if (reason.contains("profile in use"))
            return tr("게임이 이미 실행 중입니다.", "The game is already running.");
        if (reason.contains("cannot save play settings"))
            return tr("게임 설정을 저장하지 못했습니다. 저장 공간을 확인하세요.", "Couldn't save settings. Check your available disk space.");
        if (reason.contains("play profile"))
            return tr("ZombieGuard 저장 폴더를 열 수 없습니다.", "Can't open the ZombieGuard save folder.");
        if (reason.contains("profile game version changed"))
            return tr("원래 게임 버전을 선택하거나 모드 → 설치 셸 → 게임 사본 초기화 후 다시 설치하세요.",
                    "Select the original game version or use Mods → Install shell → Reset game copy and reinstall.");
        if (reason.contains("game version"))
            return tr("고급 옵션에서 설치된 게임 버전을 다시 선택하세요.", "Choose an installed version in Advanced.");
        if (reason.contains("local agent JAR") || reason.contains("workshop.json")
                || (reason.contains("agent JAR") && "local".equals(System.getProperty("zombieguard.package"))))
            return tr("앱 파일을 확인할 수 없습니다. 테스트용은 -local.zip 전체를 새 폴더에 다시 풀어 주세요. 창작마당 구독은 필요 없습니다.",
                    "App verification failed. For local testing, extract the entire -local.zip into a new folder. No Workshop subscription is needed.");
        if (reason.contains("Workshop") || reason.contains("agent JAR"))
            return tr("배포용 앱에는 같은 버전의 창작마당 구독이 필요합니다. 게시 전 테스트는 -local.zip을 사용하세요.", "Release builds require the matching Workshop subscription. For testing before publication, use the -local.zip build.");
        if (reason.contains("mod") || hasMods)
            return tr("모드 목록에서 누락된 모드를 빼거나 모드를 끄고 다시 실행하세요.", "Remove missing mods or clear the list and try again.");
        return tr("게임을 시작하지 못했습니다. 게임 설치와 앱 버전을 확인하세요.", "Could not start. Check your game installation and app version.");
    }

    // Stop can arrive as soon as the child starts, even before start() returns.
    static final class SteamSession {
        private Process child;

        synchronized Process start(ProcessBuilder command) throws IOException {
            Runtime.getRuntime().addShutdownHook(new Thread(this::stop));
            child = command.start();
            return child;
        }

        synchronized void stop() {
            if (child == null || !child.isAlive()) return;
            try {
                child.getOutputStream().close();
            } catch (IOException ignored) {
                // Already closed.
            }
            try {
                child.waitFor(20, java.util.concurrent.TimeUnit.SECONDS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
    }

    public static void main(String[] args) {
        boolean steam = args.length == 4 && args[3].equals("steam");
        if (!steam && args.length != 3) throw new IllegalArgumentException("Open ZombieGuard");
        String problem;
        try {
            Profile active = Profile.active();
            Options saved = active.options();
            Path library = Path.of(args[1]);
            boolean direct = steam && saved.skipLauncher;
            // Steam Stop sends Quit to this process even if it has no window.
            if (steam && System.getProperty("os.name").startsWith("Mac") && !GraphicsEnvironment.isHeadless()) {
                if (direct) System.setProperty("apple.awt.UIElement", "true");
                Desktop.getDesktop().setQuitHandler((event, response) -> response.performQuit());
            }
            if (!direct) {
                SwingUtilities.invokeLater(() -> new Launcher(args[0], library, args[2], saved, steam, active));
                return;
            }
            problem = playGame(active, saved, args[0], library.resolve("common"), null, true, child -> {}, message -> {}, text -> {});
            if (problem == null) System.exit(0);
        } catch (IOException | IllegalArgumentException e) {
            problem = tr("앱 설정을 읽을 수 없습니다. 이 파일을 확인하세요.\n",
                         "Could not read settings. Check this file.\n") + CONFIG;
        }
        JOptionPane.showMessageDialog(null, problem, "ZombieGuard", JOptionPane.ERROR_MESSAGE);
        System.exit(1);
    }
}
