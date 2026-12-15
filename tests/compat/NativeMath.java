package compat;

/** Loads the tiny test JNI library from -Dnative.lib and calls its native arithmetic. */
public final class NativeMath {
    static {
        String lib = System.getProperty("native.lib");
        if (lib == null || lib.isBlank()) {
            throw new IllegalStateException("native.lib system property is not set");
        }
        System.load(lib);
    }

    private NativeMath() {}

    public static native int add(int a, int b);
}
