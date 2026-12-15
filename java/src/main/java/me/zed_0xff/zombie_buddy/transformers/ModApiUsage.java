package me.zed_0xff.zombie_buddy.transformers;

import java.util.Collections;
import java.util.EnumMap;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Set;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ConstantDynamic;
import org.objectweb.asm.Handle;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

import me.zed_0xff.zombie_buddy.Logger;

/**
 * Advisory bytecode summary of a mod's direct method references to process,
 * filesystem, network, and native-loading APIs. This only reads class bytes;
 * it never loads or invokes mod classes and never changes transformation
 * output.
 */
public final class ModApiUsage {
    private static final Logger.Instance LOG = Logger.get("ModApiUsage");

    public enum Category {
        PROCESS("process"),
        FILESYSTEM("filesystem"),
        NETWORK("network"),
        NATIVE("native");

        private final String label;

        Category(String label) {
            this.label = label;
        }

        public String label() {
            return label;
        }
    }

    private static final Set<String> PROCESS_OWNERS = Set.of(
        "java/lang/ProcessBuilder",
        "java/lang/ProcessImpl",
        "java/lang/Process",
        "java/lang/ProcessHandle",
        "java/lang/ProcessHandleImpl"
    );

    private static final Set<String> FILESYSTEM_OWNERS = Set.of(
        "java/io/File",
        "java/io/FileInputStream",
        "java/io/FileOutputStream",
        "java/io/FileReader",
        "java/io/FileWriter",
        "java/io/RandomAccessFile",
        "java/nio/file/Files",
        "java/nio/file/Path",
        "java/nio/file/Paths",
        "java/nio/file/FileSystem",
        "java/nio/file/FileSystems",
        "java/nio/file/FileStore",
        "java/nio/file/DirectoryStream",
        "java/nio/file/FileVisitor",
        "java/nio/file/SimpleFileVisitor",
        "java/nio/channels/FileChannel"
    );

    private static final Set<String> NETWORK_OWNERS = Set.of(
        "java/net/Socket",
        "java/net/ServerSocket",
        "java/net/URL",
        "java/net/URLConnection",
        "java/net/HttpURLConnection",
        "java/net/http/HttpClient",
        "java/net/http/HttpRequest",
        "java/net/http/HttpResponse",
        "java/net/InetAddress",
        "java/net/InetSocketAddress",
        "java/net/DatagramSocket",
        "java/net/MulticastSocket",
        "java/net/SocketFactory",
        "java/net/Proxy",
        "java/nio/channels/SocketChannel",
        "java/nio/channels/ServerSocketChannel",
        "java/nio/channels/DatagramChannel",
        "javax/net/ssl/SSLSocket",
        "javax/net/ssl/SSLServerSocket",
        "javax/net/ssl/SSLSocketFactory"
    );

    private final Map<Category, Integer> m_counts = new EnumMap<>(Category.class);
    private int m_classCount;

    public static ModApiUsage scan(byte[] classBytes) {
        ModApiUsage usage = new ModApiUsage();
        usage.addClass(classBytes);
        return usage;
    }

    public void addClass(byte[] classBytes) {
        addClass("", classBytes);
    }

    public void addClass(String className, byte[] classBytes) {
        if (classBytes == null || classBytes.length == 0) return;
        try {
            ClassReader reader = new ClassReader(classBytes);
            reader.accept(new CountingVisitor(), ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
            m_classCount++;
        } catch (RuntimeException | StackOverflowError ignored) {
            // Advisory analysis must never affect mod loading or transformation.
        }
    }

    public int classCount() {
        return m_classCount;
    }

    public int count(Category category) {
        return m_counts.getOrDefault(category, 0);
    }

    public boolean isEmpty() {
        return m_counts.isEmpty();
    }

    /** Only non-zero categories, e.g. {@code process=2, filesystem=1}. */
    public String summary() {
        StringBuilder sb = new StringBuilder();
        for (Category category : Category.values()) {
            int count = count(category);
            if (count <= 0) continue;
            if (sb.length() > 0) sb.append(", ");
            sb.append(category.label()).append('=').append(count);
        }
        return sb.toString();
    }

    public void logSummary(String label) {
        String summary = summary();
        if (summary.isEmpty()) return;
        LOG.info("mod API references", label == null || label.isBlank() ? "mod" : label, summary);
    }

    private void record(String owner, String name) {
        Category category = classify(owner, name);
        if (category != null) {
            m_counts.merge(category, 1, Integer::sum);
        }
    }

    private static Category classify(String owner, String name) {
        if (owner == null) return null;

        if ("java/lang/System".equals(owner)) {
            return "load".equals(name) || "loadLibrary".equals(name) ? Category.NATIVE : null;
        }
        if ("java/lang/Runtime".equals(owner)) {
            if ("exec".equals(name)) return Category.PROCESS;
            if ("load".equals(name) || "loadLibrary".equals(name)) return Category.NATIVE;
            return null;
        }
        if ("java/lang/ClassLoader".equals(owner)) {
            return "findLibrary".equals(name) ? Category.NATIVE : null;
        }
        if ("com/sun/jna/Native".equals(owner) || "com/sun/jna/NativeLibrary".equals(owner)) {
            return Category.NATIVE;
        }
        if (owner.startsWith("java/lang/foreign/")) {
            return Category.NATIVE;
        }
        if (PROCESS_OWNERS.contains(owner)) return Category.PROCESS;
        if (FILESYSTEM_OWNERS.contains(owner)) return Category.FILESYSTEM;
        if (NETWORK_OWNERS.contains(owner)) return Category.NETWORK;
        return null;
    }

    private final class CountingVisitor extends ClassVisitor {
        CountingVisitor() {
            super(Opcodes.ASM9);
        }

        @Override
        public MethodVisitor visitMethod(int access, String name, String descriptor, String signature, String[] exceptions) {
            return new MethodVisitor(Opcodes.ASM9) {
                @Override
                public void visitMethodInsn(int opcode, String owner, String name, String descriptor, boolean isInterface) {
                    record(owner, name);
                }

                @Override
                public void visitInvokeDynamicInsn(String name, String descriptor, Handle bsm, Object... bsmArgs) {
                    countHandleArg(bsm);
                    for (Object arg : bsmArgs) {
                        countHandleArg(arg);
                    }
                }

                @Override
                public void visitLdcInsn(Object value) {
                    countHandleArg(value);
                }
            };
        }
    }

    private void countHandleArg(Object arg) {
        countHandleArg(arg, Collections.newSetFromMap(new IdentityHashMap<>()), 0);
    }

    private void countHandleArg(Object arg, Set<ConstantDynamic> active, int depth) {
        if (depth > 64) return;
        if (arg instanceof Handle handle) {
            record(handle.getOwner(), handle.getName());
        } else if (arg instanceof ConstantDynamic dynamic) {
            if (!active.add(dynamic)) return;
            try {
                countHandleArg(dynamic.getBootstrapMethod(), active, depth + 1);
                for (int i = 0; i < dynamic.getBootstrapMethodArgumentCount(); i++) {
                    countHandleArg(dynamic.getBootstrapMethodArgument(i), active, depth + 1);
                }
            } finally {
                active.remove(dynamic);
            }
        }
    }
}
