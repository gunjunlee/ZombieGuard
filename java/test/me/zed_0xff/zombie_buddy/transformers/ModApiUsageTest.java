package me.zed_0xff.zombie_buddy.transformers;

import static org.assertj.core.api.Assertions.assertThat;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.PrintStream;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;

import org.junit.jupiter.api.Test;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.ConstantDynamic;
import org.objectweb.asm.Handle;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

import me.zed_0xff.zombie_buddy.transformers.ModApiUsage.Category;

class ModApiUsageTest {
    static final class ProcessFixture {
        void run() throws Exception {
            new ProcessBuilder("true").start();
        }
    }

    static final class RuntimeFixture {
        void run() throws Exception {
            Runtime.getRuntime().exec("true");
        }
    }

    static final class FileFixture {
        boolean check() {
            return new File("x").exists();
        }
    }

    static final class NetworkFixture {
        void open() throws Exception {
            new Socket();
        }
    }

    static final class NativeFixture {
        void load() {
            System.loadLibrary("fixture");
        }
    }

    static final class CleanFixture {
        int add(int a, int b) {
            return a + b;
        }
    }

    @Test
    void countsDirectProcessFilesystemNetworkAndNativeReferences() throws Exception {
        ModApiUsage usage = new ModApiUsage();
        usage.addClass(ProcessFixture.class.getName(), classBytes(ProcessFixture.class));
        usage.addClass(RuntimeFixture.class.getName(), classBytes(RuntimeFixture.class));
        usage.addClass(FileFixture.class.getName(), classBytes(FileFixture.class));
        usage.addClass(NetworkFixture.class.getName(), classBytes(NetworkFixture.class));
        usage.addClass(NativeFixture.class.getName(), classBytes(NativeFixture.class));

        assertThat(usage.count(Category.PROCESS)).isEqualTo(3);
        assertThat(usage.count(Category.FILESYSTEM)).isEqualTo(2);
        assertThat(usage.count(Category.NETWORK)).isEqualTo(1);
        assertThat(usage.count(Category.NATIVE)).isEqualTo(1);
        assertThat(usage.summary())
            .isEqualTo("process=3, filesystem=2, network=1, native=1");
    }

    @Test
    void cleanClassesProduceNoMeaningfulSummary() throws Exception {
        ModApiUsage usage = new ModApiUsage();
        usage.addClass(CleanFixture.class.getName(), classBytes(CleanFixture.class));

        assertThat(usage.isEmpty()).isTrue();
        assertThat(usage.summary()).isEmpty();
    }

    @Test
    void pipelineLogsSummaryForModJarButNotBundledJarBytes() throws Exception {
        Path jar = jarWith(ProcessFixture.class, CleanFixture.class);
        String pkg = ModApiUsageTest.class.getPackageName();
        byte[] jarBytes = Files.readAllBytes(jar);

        synchronized (ModApiUsageTest.class) {
            String bundled = capture(() -> Pipeline.transformPatchJar(jarBytes, "me.zed_0xff.zombie_buddy.patches"));
            assertThat(bundled).doesNotContain("mod API references");

            String modBytes = capture(() -> Pipeline.transformPatchJar(jarBytes, pkg));
            assertThat(modBytes).contains("mod API references");
            assertThat(modBytes).contains("process=2");

            String mod = capture(() -> Pipeline.transformPatchJar(jar, pkg));
            assertThat(mod).contains("mod API references");
            assertThat(mod).contains("process=2");
        }
    }


    @Test
    void countsBootstrapHandleReferences() {
        ClassWriter cw = new ClassWriter(0);
        cw.visit(Opcodes.V17, Opcodes.ACC_PUBLIC, "fixture/BootstrapFixture", null, "java/lang/Object", null);
        MethodVisitor mv = cw.visitMethod(Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC, "bootstraps", "()V", null, null);
        mv.visitCode();
        Handle loadLib = new Handle(Opcodes.H_INVOKESTATIC, "java/lang/System", "loadLibrary", "(Ljava/lang/String;)V", false);
        Handle fileExists = new Handle(Opcodes.H_INVOKESTATIC, "java/io/File", "exists", "(Ljava/io/File;)Z", false);
        mv.visitInvokeDynamicInsn("load", "()V", loadLib, fileExists);
        Handle exec = new Handle(Opcodes.H_INVOKESTATIC, "java/lang/Runtime", "exec", "(Ljava/lang/String;)Ljava/lang/Process;", false);
        mv.visitLdcInsn(new ConstantDynamic("exec", "I", exec, "true"));
        mv.visitInsn(Opcodes.POP);
        mv.visitInsn(Opcodes.RETURN);
        mv.visitMaxs(1, 0);
        mv.visitEnd();
        cw.visitEnd();

        ModApiUsage usage = ModApiUsage.scan(cw.toByteArray());
        assertThat(usage.count(Category.PROCESS)).isEqualTo(1);
        assertThat(usage.count(Category.FILESYSTEM)).isEqualTo(1);
        assertThat(usage.count(Category.NATIVE)).isEqualTo(1);
        assertThat(usage.summary()).isEqualTo("process=1, filesystem=1, native=1");
    }

    @Test
    void recursiveConstantDynamicStaysAdvisory() throws Exception {
        Object[] args = new Object[1];
        Handle loadLib = new Handle(Opcodes.H_INVOKESTATIC, "java/lang/System", "loadLibrary", "(Ljava/lang/String;)V", false);
        ConstantDynamic recursive = new ConstantDynamic("recursive", "I", loadLib, args);
        args[0] = recursive;

        ModApiUsage usage = new ModApiUsage();
        var method = ModApiUsage.class.getDeclaredMethod("countHandleArg", Object.class);
        method.setAccessible(true);
        method.invoke(usage, recursive);

        assertThat(usage.count(Category.NATIVE)).isEqualTo(1);
        assertThat(usage.summary()).isEqualTo("native=1");
    }

    private static byte[] classBytes(Class<?> cls) throws IOException {
        String path = "/" + cls.getName().replace('.', '/') + ".class";
        try (var in = cls.getResourceAsStream(path)) {
            assertThat(in).isNotNull();
            return in.readAllBytes();
        }
    }

    private static Path jarWith(Class<?>... classes) throws IOException {
        Path jar = Files.createTempFile("mod-api-usage-", ".jar");
        jar.toFile().deleteOnExit();
        try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar))) {
            for (Class<?> cls : classes) {
                String entryName = cls.getName().replace('.', '/') + ".class";
                out.putNextEntry(new JarEntry(entryName));
                out.write(classBytes(cls));
                out.closeEntry();
            }
        }
        return jar;
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws Exception;
    }

    private static String capture(ThrowingRunnable runnable) throws Exception {
        PrintStream oldOut = System.out;
        PrintStream oldErr = System.err;
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ByteArrayOutputStream err = new ByteArrayOutputStream();
        PrintStream capOut = new PrintStream(out, true, StandardCharsets.UTF_8);
        PrintStream capErr = new PrintStream(err, true, StandardCharsets.UTF_8);
        System.setOut(capOut);
        System.setErr(capErr);
        try {
            runnable.run();
        } finally {
            capOut.flush();
            capErr.flush();
            System.setOut(oldOut);
            System.setErr(oldErr);
        }
        return out.toString(StandardCharsets.UTF_8) + err.toString(StandardCharsets.UTF_8);
    }
}
