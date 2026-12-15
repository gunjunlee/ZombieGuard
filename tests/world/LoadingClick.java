import java.lang.instrument.Instrumentation;
import me.zed_0xff.zombie_buddy.Agent;
import me.zed_0xff.zombie_buddy.Callbacks;

/** Local test only. Advance the loaded world's click prompt once, never the terms screen. */
public final class LoadingClick {
    public static void premain(String args, Instrumentation inst) {
        // Stop only this disposable test JVM before the outer launcher timeout.
        Thread.ofPlatform().daemon().start(() -> {
            try { Thread.sleep(300_000); } catch (InterruptedException e) { return; }
            Runtime.getRuntime().halt(71);
        });
        Agent.premain(args, inst);
        Callbacks.onGameInitComplete.register(() -> Thread.ofPlatform().daemon().start(LoadingClick::waitForPrompt));
    }

    private static void waitForPrompt() {
        try {
            var current = Class.forName("zombie.GameWindow").getField("states").get(null);
            var state = current.getClass().getField("current");
            var loading = Class.forName("zombie.gameStates.GameLoadingState", false, current.getClass().getClassLoader());
            var ready = loading.getDeclaredField("done");
            var shown = loading.getDeclaredField("showedClickToSkip");
            var click = loading.getDeclaredField("forceDone");
            ready.setAccessible(true);
            shown.setAccessible(true);
            click.setAccessible(true);
            for (int i = 0; i < 2400; i++) {
                Thread.sleep(100);
                Object screen = state.get(current);
                if (loading.isInstance(screen) && ready.getBoolean(null) && shown.getBoolean(null)) {
                    Thread.sleep(750);
                    if (state.get(current) == screen && shown.getBoolean(null)) click.setBoolean(screen, true);
                    return;
                }
            }
        } catch (ReflectiveOperationException | InterruptedException e) {
            throw new IllegalStateException("Unsupported game loading screen", e);
        }
    }
}
