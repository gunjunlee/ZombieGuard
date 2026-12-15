package compat;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;

public final class SandboxJvmDriver {
    private SandboxJvmDriver() {}

    public static void main(String[] args) throws Exception {
        CompatMain.main(new String[] { "agent" });

        Path world = Path.of(System.getProperty("java.io.tmpdir"), "내 월드.txt");
        Files.writeString(world, "ok");
        if (!"ok".equals(Files.readString(world))) {
            throw new AssertionError("non-ASCII save path");
        }
        Files.delete(world);

        Field secret = CompatTarget.class.getDeclaredField("secret");
        secret.setAccessible(true);
        Method secretMethod = CompatTarget.class.getDeclaredMethod("secretMethod");
        secretMethod.setAccessible(true);
        CompatTarget target = new CompatTarget();
        if (!Integer.valueOf(7).equals(secret.get(target))) {
            throw new AssertionError("reflection private field");
        }
        if (!Integer.valueOf(14).equals(secretMethod.invoke(target))) {
            throw new AssertionError("reflection private method");
        }
        if (NativeMath.add(20, 22) != 42) {
            throw new AssertionError("JNI native add");
        }
        System.out.println("SANDBOX_JVM_OK agent-transform=4242 reflection=ok jni=42");
        HotProbe.main(new String[0]);
    }
}
