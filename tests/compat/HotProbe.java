package compat;

/** Hot method used to observe JVM JIT compilation output. */
public final class HotProbe {
    private HotProbe() {}

    static long hotSum(int n) {
        long sum = 0;
        for (int i = 0; i < n; i++) {
            sum += i;
        }
        return sum;
    }

    public static void main(String[] args) {
        long total = 0;
        for (int i = 0; i < 200000; i++) {
            total += hotSum(100);
        }
        if (total != 990_000_000L) {
            throw new AssertionError("unexpected hotSum total: " + total);
        }
        System.out.println("JIT_SUM=" + total);
    }
}
