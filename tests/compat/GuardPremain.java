package me.zed_0xff.zombie_buddy;

/** Minimal premain wrapper used by standalone CI to exercise the production SandboxGuard. */
public final class GuardPremain {
    private GuardPremain() {}

    public static void premain(String agentArgs, java.lang.instrument.Instrumentation inst) {
        SandboxGuard.enforce();
    }
}
