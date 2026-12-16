package me.zed_0xff.zombie_buddy;

import me.zed_0xff.zombie_buddy.transformers.TransformedJar;
import net.bytebuddy.dynamic.loading.ClassInjector;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;

import java.io.IOException;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.Proxy;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.jar.JarOutputStream;

import static org.junit.jupiter.api.Assertions.*;

class ModJarInjectorTest {
    @Test
    void stagedJarRequiresMatchingReadOnlyFile(@TempDir Path root) throws IOException {
        Path home = Files.createDirectories(root.resolve("allowed"));
        Path source = Files.createDirectories(root.resolve("readonly/mods/Test/libs")).resolve("mod.jar");
        Files.writeString(source, "approved");
        Path mod = Files.createDirectories(home.resolve("Zomboid/mods/Test/libs")).resolve("mod.jar");
        Files.createLink(mod, source);
        assertEquals(source, Loader.stagedJar(home, mod));
        Files.delete(mod);
        Files.writeString(mod, "substituted");
        assertThrows(IOException.class, () -> Loader.stagedJar(home, mod));
        assertThrows(IOException.class, () -> Loader.stagedJar(home, Files.createFile(root.resolve("foreign.jar"))));
    }

    @Test
    void legacyClassPrefetchCannotInspectOrModifyTheJvm() throws Exception {
        var field = Loader.class.getDeclaredField("g_instrumentation");
        field.setAccessible(true);
        var legacy = (Instrumentation) field.get(null);
        assertNull(Loader.getInstrumentation());
        assertEquals(0, legacy.getAllLoadedClasses().length);
        assertFalse(legacy.isModifiableClass(Loader.class));
        assertFalse(legacy.isRedefineClassesSupported());
        assertFalse(legacy.isRetransformClassesSupported());
        assertThrows(SecurityException.class, () -> legacy.addTransformer(null));
        assertThrows(SecurityException.class, () -> legacy.redefineClasses());
        assertThrows(SecurityException.class, () -> legacy.retransformClasses(Loader.class));
        assertThrows(SecurityException.class, () -> legacy.appendToSystemClassLoaderSearch(null));
        assertThrows(SecurityException.class, () -> legacy.getInitiatedClasses(null));
    }

    @Test
    void onlyExactGamePatchesAreAllowed() throws Exception {
        assertTrue(PatchEngine.allowedTarget("zombie.GameWindow", "init"));
        assertTrue(PatchEngine.allowedTarget("org.lwjglx.opengl.Display", "update"));
        for (String name : List.of("java.lang.System", "javax.swing.JFrame", "jdk.internal.misc.Unsafe",
                "net.bytebuddy.ByteBuddy", Loader.class.getName(), "zombie.MissingClass",
                "othermod.Injected", "*", "zombie.*", "/zombie.*/", "zombie/Bad"))
            assertFalse(PatchEngine.allowedTarget(name, "init"), name);
        for (String method : List.of("*", "i*", "/init/", "<clinit>", ""))
            assertFalse(PatchEngine.allowedTarget("zombie.GameWindow", method), method);
        assertFalse(PatchEngine.allowedTarget("org.lwjglx.opengl.Display", "destroy"));
        assertThrows(SecurityException.class, () -> PatchEngine.applyPatches(List.of(), null, null));
        assertThrows(SecurityException.class, () -> Loader.initializeInstrumentation(null));
        assertThrows(SecurityException.class, () -> Loader.loadResourceJar("patches.jar", "example", Loader.Phase.PREMAIN));
        assertThrows(SecurityException.class, () -> PatchTransformer.preparePatch(null, null));
    }

    @Test
    void rejectInvalidPatchBeforeDefiningClasses() throws Exception {
        String name = "example.TestPatch";
        for (String target : List.of("zombie.GameWindow", "java.lang.String", "*")) {
            var cw = new ClassWriter(0);
            cw.visit(Opcodes.V17, Opcodes.ACC_PUBLIC, "example/TestPatch", null, "java/lang/Object", null);
            var patch = cw.visitAnnotation("Lme/zed_0xff/zombie_buddy/annotations/Patch;", true);
            patch.visit("className", target);
            patch.visit("methodName", "init");
            patch.visitEnd();
            cw.visitEnd();
            var jar = new TransformedJar(Map.of(name, cw.toByteArray()), Map.of(), List.of(name), null, null);
            if (target.equals("zombie.GameWindow")) PatchEngine.validateMod(jar);
            else assertThrows(IOException.class, () -> PatchEngine.validateMod(jar));
        }
        var reserved = new TransformedJar(Map.of(Loader.class.getName(), new byte[0]), Map.of(), List.of(), null, null);
        assertThrows(IOException.class, () -> PatchEngine.validateMod(reserved));
    }

    @TempDir
    Path tempDir;

    private static Instrumentation recordingInstrumentation(List<String> appended) {
        return (Instrumentation) Proxy.newProxyInstance(Instrumentation.class.getClassLoader(),
                new Class<?>[] { Instrumentation.class }, (proxy, method, args) -> {
                    if (method.getName().equals("appendToSystemClassLoaderSearch")) {
                        JarFile file = (JarFile) args[0];
                        var entries = file.entries();
                        while (entries.hasMoreElements()) appended.add(entries.nextElement().getName());
                        return null;
                    }
                    if (method.getName().equals("appendToBootstrapClassLoaderSearch")) {
                        throw new AssertionError("unexpected bootstrap append");
                    }
                    if (method.getName().equals("toString")) return "recording-instrumentation";
                    if (method.getName().equals("hashCode")) return System.identityHashCode(proxy);
                    if (method.getName().equals("equals")) return proxy == args[0];
                    Class<?> type = method.getReturnType();
                    if (type == boolean.class) return false;
                    if (type == byte.class) return (byte) 0;
                    if (type == short.class) return (short) 0;
                    if (type == int.class) return 0;
                    if (type == long.class) return 0L;
                    if (type == float.class) return 0f;
                    if (type == double.class) return 0d;
                    if (type == char.class) return '\0';
                    return null;
                });
    }
    private static byte[] classBytes(String name, int access, String superName, String... interfaces) {
        ClassWriter cw = new ClassWriter(0);
        String[] internalInterfaces = new String[interfaces.length];
        for (int i = 0; i < interfaces.length; i++) {
            internalInterfaces[i] = interfaces[i].replace('.', '/');
        }
        cw.visit(Opcodes.V17, access, name.replace('.', '/'), null, superName.replace('.', '/'), internalInterfaces);
        cw.visitEnd();
        return cw.toByteArray();
    }

    /** Subtypes first, so plain map order defines them before their supertypes. */
    private static Map<String, byte[]> subtypesFirst() {
        Map<String, byte[]> classes = new LinkedHashMap<>();
        classes.put("zbtest.AImpl", classBytes("zbtest.AImpl", Opcodes.ACC_PUBLIC, "zbtest.ZBase", "zbtest.ZApi"));
        classes.put("zbtest.ZBase", classBytes("zbtest.ZBase", Opcodes.ACC_PUBLIC | Opcodes.ACC_ABSTRACT, "java.lang.Object"));
        classes.put("zbtest.ZApi", classBytes("zbtest.ZApi",
                Opcodes.ACC_PUBLIC | Opcodes.ACC_INTERFACE | Opcodes.ACC_ABSTRACT, "java.lang.Object"));
        return classes;
    }

    @Test
    void ordersSupertypesFirst() {
        Map<String, byte[]> classes = new LinkedHashMap<>();
        classes.put("zbtest.AImpl", classBytes("zbtest.AImpl", Opcodes.ACC_PUBLIC, "zbtest.ZBase", "zbtest.ZApi"));
        classes.put("zbtest.ZBase", classBytes("zbtest.ZBase", Opcodes.ACC_PUBLIC | Opcodes.ACC_ABSTRACT, "java.lang.Object"));
        classes.put("zbtest.ZApi", classBytes("zbtest.ZApi",
                Opcodes.ACC_PUBLIC | Opcodes.ACC_INTERFACE | Opcodes.ACC_ABSTRACT, "java.lang.Object"));
        List<String> order = new ArrayList<>(ModJarInjector.inDefinitionOrder(classes).keySet());
        assertEquals(3, order.size());
        assertTrue(order.indexOf("zbtest.ZBase") < order.indexOf("zbtest.AImpl"));
        assertTrue(order.indexOf("zbtest.ZApi") < order.indexOf("zbtest.AImpl"));
    }

    @Test
    void orderedInjectionDefinesAll() throws Exception {
        ClassLoader loader = new URLClassLoader(new URL[0], null);
        Map<String, Class<?>> injected =
                new ClassInjector.UsingUnsafe(loader).injectRaw(ModJarInjector.inDefinitionOrder(subtypesFirst()));
        assertEquals(3, injected.size());
        Class<?> impl = loader.loadClass("zbtest.AImpl");
        assertEquals("zbtest.ZBase", impl.getSuperclass().getName());
        assertEquals("zbtest.ZApi", impl.getInterfaces()[0].getName());
    }

    @Test
    void injectMergedDefinesSubtypeHashedBeforeSupertype() throws Exception {
        // injectMerged collects the classes in a HashMap, so pick names whose hash order puts the
        // implementation first: unordered, it would be defined before its interface.
        String impl = null;
        String api = null;
        for (int i = 0; impl == null; i++) {
            String a = "zbtest.merged.ZApi" + i;
            String b = "zbtest.merged.AImpl" + i;
            Map<String, Object> probe = new HashMap<>();
            probe.put(a, 0);
            probe.put(b, 0);
            if (probe.keySet().iterator().next().equals(b)) {
                impl = b;
                api = a;
            }
        }
        Map<String, byte[]> classes = new HashMap<>();
        classes.put(api, classBytes(api, Opcodes.ACC_PUBLIC | Opcodes.ACC_INTERFACE | Opcodes.ACC_ABSTRACT, "java.lang.Object"));
        classes.put(impl, classBytes(impl, Opcodes.ACC_PUBLIC, "java.lang.Object", api));
        TransformedJar jar = new TransformedJar(classes, Map.of(), List.of(), null, null);

        ClassLoader loader = ModJarInjector.injectMerged(jar, null, "zbtest.merged");
        String implName = impl;
        assertDoesNotThrow(() -> Class.forName(implName, false, loader));
    }

    @Test
    void injectMergedSetsCanonicalCodeSourceForDefinedClasses() throws Exception {
        Path source = tempDir.resolve("canonical-source.jar");
        try (var jarOut = new JarOutputStream(Files.newOutputStream(source))) {
            jarOut.putNextEntry(new JarEntry("META-INF/MANIFEST.MF"));
            jarOut.closeEntry();
        }
        Map<String, byte[]> classes = new LinkedHashMap<>();
        classes.put("zbtest.merged.codesrc.One", classBytes("zbtest.merged.codesrc.One", Opcodes.ACC_PUBLIC, "java.lang.Object"));
        classes.put("zbtest.merged.codesrc.Two", classBytes("zbtest.merged.codesrc.Two", Opcodes.ACC_PUBLIC, "java.lang.Object"));
        TransformedJar jar = new TransformedJar(classes, Map.of(), List.of(), null, null);

        ClassLoader loader = ModJarInjector.injectMerged(jar, source, "zbtest.merged.codesrc");
        URL expected = source.toRealPath().toUri().toURL();
        for (String name : classes.keySet()) {
            Class<?> defined = Class.forName(name, false, loader);
            var codeSource = defined.getProtectionDomain().getCodeSource();
            assertNotNull(codeSource, name);
            assertEquals(expected, codeSource.getLocation(), name);
        }
    }

    @Test
    void injectMergedAppendsOnlyPackageDataResources() throws Exception {
        Path source = tempDir.resolve("resource-source.jar");
        Files.createFile(source);
        Map<String, byte[]> classes = Map.of(
                "zbtest.merged.resources.Probe", classBytes("zbtest.merged.resources.Probe",
                        Opcodes.ACC_PUBLIC, "java.lang.Object"));
        Map<String, byte[]> resources = new LinkedHashMap<>();
        resources.put("zbtest/merged/resources/data.txt", new byte[] { 1 });
        resources.put("zbtest/merged/resources/nested/config.properties", new byte[] { 2 });
        resources.put("zbtest/merged/resources/Hidden.class", new byte[] { 3 });
        resources.put("META-INF/MANIFEST.MF", new byte[] { 4 });
        resources.put("META-INF/services/example.Service", new byte[] { 5 });
        resources.put("zbtest/merged/resources/../escape.txt", new byte[] { 6 });
        resources.put("zbtest/merged/resources\\bad.txt", new byte[] { 7 });
        resources.put("other/pkg/data.txt", new byte[] { 8 });
        resources.put("resources-hashes.properties", new byte[] { 9 });
        resources.put("unrelated-hashes.properties", new byte[] { 10 });
        resources.put("zbtest/merged/resources/Hidden.CLASS", new byte[] { 11 });
        TransformedJar jar = new TransformedJar(classes, resources, List.of(), null, null);
        List<String> appended = new ArrayList<>();
        var field = Loader.class.getDeclaredField("instrumentation");
        field.setAccessible(true);
        Instrumentation previous = (Instrumentation) field.get(null);
        field.set(null, recordingInstrumentation(appended));
        assertNull(Loader.getInstrumentation());
        try {
            ClassLoader loader = ModJarInjector.injectMerged(jar, source, "zbtest.merged.resources");
            assertNotNull(loader.loadClass("zbtest.merged.resources.Probe"));
        } finally {
            field.set(null, previous);
        }

        Set<String> expected = Set.of(
                "resources-hashes.properties",
                "zbtest/merged/resources/data.txt",
                "zbtest/merged/resources/nested/config.properties");
        assertEquals(expected, new HashSet<>(appended));
        assertEquals(expected.size(), appended.size(), "duplicate resource entries");
        assertTrue(appended.stream().noneMatch(name -> name.endsWith(".class")));
        assertTrue(appended.stream().noneMatch(name -> name.startsWith("META-INF/")));
        assertTrue(appended.stream().noneMatch(name -> name.contains("..") || name.contains("\\")));
        assertTrue(appended.stream().allMatch(name -> name.startsWith("zbtest/merged/resources/")
                || name.equals("resources-hashes.properties")));
    }

    @Test
    void injectMergedMissingInstrumentationRejectsResourcesBeforeDefiningClasses() throws Exception {
        Path source = tempDir.resolve("no-instrumentation-source.jar");
        Files.createFile(source);
        String className = "zbtest.merged.noinstrument.Probe";
        TransformedJar jar = new TransformedJar(
                Map.of(className, classBytes(className, Opcodes.ACC_PUBLIC, "java.lang.Object")),
                Map.of("zbtest/merged/noinstrument/data.txt", new byte[] { 1 }),
                List.of(), null, null);
        var field = Loader.class.getDeclaredField("instrumentation");
        field.setAccessible(true);
        Instrumentation previous = (Instrumentation) field.get(null);
        field.set(null, null);
        try {
            assertThrows(IOException.class,
                    () -> ModJarInjector.injectMerged(jar, source, "zbtest.merged.noinstrument"));
            assertThrows(ClassNotFoundException.class,
                    () -> Class.forName(className, false, ModJarInjector.class.getClassLoader()));
        } finally {
            field.set(null, previous);
        }
        assertSame(previous, field.get(null));
    }
}
