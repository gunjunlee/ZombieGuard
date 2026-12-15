package compat;

/** Harmless target for reflection, classfile API, and separate test-agent instrumentation checks. */
public class CompatTarget {
    private int secret = 7;

    private int secretMethod() {
        return secret * 2;
    }

    public int value() {
        return 1;
    }
}
