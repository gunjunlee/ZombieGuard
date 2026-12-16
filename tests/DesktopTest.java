import java.awt.*;
import java.awt.event.WindowEvent;
import java.nio.file.*;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.*;
import java.util.function.Predicate;
import javax.swing.*;

/** Runs on a real desktop or Xvfb, with no Steam installation or user files. */
public final class DesktopTest {
    static Launcher app;

    static <T> T find(Container parent, Class<T> type, Predicate<T> accept) {
        for (Component c : parent.getComponents()) {
            if (type.isInstance(c) && accept.test(type.cast(c))) return type.cast(c);
            if (c instanceof Container group) {
                T match = find(group, type, accept);
                if (match != null) return match;
            }
        }
        return null;
    }

    static void apply() {
        find(app.frame, JButton.class, b -> "Apply".equals(b.getText())).doClick();
    }

    static void test(Path home, String child) throws Exception {
        if (!Launcher.CONFIG.startsWith(home)) throw new AssertionError("expected temporary home");
        Path library = home.resolve("steamapps");
        Files.createDirectories(library.resolve("common"));
        Path mod = Files.createDirectories(library.resolve("workshop/content/108600/123/mods/Test Mod"));
        Files.createDirectories(library.resolve("workshop/content/108600/456/mods/Another"));
        app = new Launcher(child, library, "27379912", Launcher.Options.read(Launcher.CONFIG), false);
        if (!app.play.isShowing() || app.play.getWidth() < 100 || app.play.getHeight() < 20)
            throw new AssertionError("Play not visible");
        app.settings.doClick();
        find(app.frame, JSlider.class, s -> true).setValue(13);
        var unsigned = find(app.frame, JCheckBox.class, b -> "Allow unsigned Java mods".equals(b.getText()));
        if (!unsigned.isShowing() || unsigned.isSelected()) throw new AssertionError("unsigned default");
        unsigned.doClick();
        apply();
        app.mods.doClick();
        JTextField search = find(app.frame, JTextField.class, t -> true);
        search.setText("123");
        var list = find(app.frame, Launcher.Picker.class, p -> true);
        if (list.getModel().getSize() != 1) throw new AssertionError("mod search");
        search.postActionEvent();
        apply();
        var saved = Launcher.Options.read(Launcher.CONFIG);
        if (saved.memory() != 13 || !saved.allowUnsignedMods() || !saved.selected().equals(List.of(mod)))
            throw new AssertionError("settings did not persist");
        var other = Launcher.Profile.create("Viewpoint + PZO");
        new Launcher.Options("", 8, List.of(), false, false).write(other.config());
        Files.writeString(other.base().resolve("name.txt"), other.name());
        Files.writeString(other.base().resolve("installed.txt"), "mods-0123456789abcdef\n");
        app.profiles.doClick();
        var dialogCheck = new CompletableFuture<Boolean>();
        SwingUtilities.invokeLater(() -> {
            for (Window window : app.frame.getOwnedWindows()) {
                if (!(window instanceof JDialog d) || !d.isShowing()) continue;
                try {
                    var source = find(d, JComboBox.class, c -> c.getItemCount() == 3);
                    var saves = find(d, JCheckBox.class, c -> c.getText().startsWith("Solo and multiplayer"));
                    var settings = find(d, JCheckBox.class, c -> c.getText().equals("Game and mod settings"));
                    if (saves.isEnabled() || settings.isEnabled()) throw new AssertionError("empty profile");
                    source.setSelectedIndex(2);
                    if (saves.isSelected() || !settings.isSelected()) throw new AssertionError("copy defaults");
                    saves.doClick();
                    if (!saves.isSelected()) throw new AssertionError("save copy");
                    source.setSelectedIndex(0);
                    dialogCheck.complete(!saves.isSelected() && !settings.isSelected());
                } catch (Throwable e) { dialogCheck.completeExceptionally(e); }
                finally { d.dispose(); }
            }
        });
        find(app.frame, JButton.class, b -> "Create".equals(b.getText())).doClick();
        if (!dialogCheck.getNow(false)) throw new AssertionError("profile choices");
        var choices = find(app.frame, JList.class, l -> l.getModel().getSize() == 2);
        var rename = find(app.frame, JButton.class, b -> "Rename".equals(b.getText()));
        var delete = find(app.frame, JButton.class, b -> "Delete".equals(b.getText()));
        if (rename == null || delete == null || rename.isEnabled() || delete.isEnabled())
            throw new AssertionError("protect default profile");
        choices.setSelectedIndex(1);
        if (!rename.isEnabled() || !delete.isEnabled()) throw new AssertionError("manage inactive profile");
        find(app.frame, JButton.class, b -> "Switch profile".equals(b.getText())).doClick();
        if (!Launcher.Profile.active().equals(other) || app.options.memory() != 8
                || app.options.allowUnsignedMods() || !app.options.selected().isEmpty())
            throw new AssertionError("profiles shared launch settings");
        app.profiles.doClick();
        if (find(app.frame, JButton.class, b -> "Delete".equals(b.getText())).isEnabled())
            throw new AssertionError("protect active profile");
        app.mods.doClick();
        if (find(app.frame, JButton.class, b -> "Install shell".equals(b.getText())) == null)
            throw new AssertionError("missing profile shell");
        app.settings.doClick();
        find(app.frame, JSlider.class, s -> true).setValue(11);
        apply();
        if (other.options().memory() != 11 || !saved.equals(Launcher.Options.read(Launcher.CONFIG)))
            throw new AssertionError("profile settings not isolated");
        app.switchProfile(Launcher.Profile.DEFAULT);
        if (Launcher.Profile.active().named() || !app.options.equals(saved))
            throw new AssertionError("default profile not restored");
        System.out.println("PASS profile switch and independent launch settings");
        app.frame.dispose();
        app = new Launcher(child, library, "27379912", saved, false);
        app.play.doClick();
    }

    static <T> T ui(Callable<T> work) throws Exception {
        var task = new FutureTask<>(work);
        SwingUtilities.invokeAndWait(task);
        return task.get();
    }

    public static void main(String[] args) throws Exception {
        // Bound modal errors and avoid leaving a child waiting on stdin.
        Thread.ofPlatform().daemon().start(() -> {
            try { Thread.sleep(30000); } catch (InterruptedException e) { return; }
            System.err.println("Desktop test timed out");
            System.exit(1);
        });
        Locale.setDefault(Locale.ENGLISH);
        Path home = Files.createTempDirectory(Path.of(args[1]), "desktop test ").toRealPath();
        System.setProperty("user.home", home.toString());
        try {
            ui(() -> { test(home, args[0]); return null; });
            Process child = null;
            for (int i = 0; i < 150 && child == null; i++) {
                Thread.sleep(40);
                child = ui(() -> app.session);
            }
            if (child == null || !child.isAlive()) throw new AssertionError("Play did not start child");
            for (int i = 0; i < 150 && ui(() -> app.pendingCopy == null); i++) Thread.sleep(40);
            if (!ui(() -> app.transfer.isEnabled() && "한글 오류 복사".equals(app.pendingCopy)))
                throw new AssertionError("missing game text");
            SwingUtilities.invokeLater(() -> app.transfer.doClick());
            JDialog preview = null;
            for (int i = 0; i < 150 && preview == null; i++) {
                Thread.sleep(40);
                preview = ui(() -> {
                    for (Window w : app.frame.getOwnedWindows())
                        if (w instanceof JDialog d && d.isShowing()) return d;
                    return null;
                });
            }
            JDialog dialog = preview;
            ui(() -> {
                if (dialog == null || find(dialog, JTextArea.class,
                        t -> !t.isEditable() && "한글 오류 복사".equals(t.getText())) == null)
                    throw new AssertionError("missing clipboard preview");
                dialog.dispatchEvent(new WindowEvent(dialog, WindowEvent.WINDOW_CLOSING));
                return null;
            });
            System.out.println("PASS manual clipboard preview and cancel");
            child.getOutputStream().close();
            if (!child.waitFor(5, TimeUnit.SECONDS) || child.exitValue() != 0)
                throw new AssertionError("child arguments or stop signal");
            for (int i = 0; i < 150; i++) {
                if (ui(() -> app.session == null && app.play.isEnabled() && app.settings.isEnabled())) {
                    // Exercise the actual close button. dispose() alone leaves JVM shutdown to AWT.
                    ui(() -> {
                        if (app.pendingCopy != null || !app.transfer.isEnabled())
                            throw new AssertionError("clipboard request survived game exit");
                        if (app.frame.getDefaultCloseOperation() != JFrame.EXIT_ON_CLOSE)
                            throw new AssertionError("launcher close still disabled");
                        System.out.println("PASS desktop window, settings, mod search, restart, Play and child exit");
                        app.frame.dispatchEvent(new WindowEvent(app.frame, WindowEvent.WINDOW_CLOSING));
                        return null;
                    });
                    throw new AssertionError("launcher did not exit on close");
                }
                Thread.sleep(40);
            }
            throw new AssertionError("launcher did not return to idle");
        } finally {
            SwingUtilities.invokeAndWait(() -> { if (app != null) app.frame.dispose(); });
        }
    }
}
