package me.zed_0xff.zombie_buddy.transformers;

import java.io.Closeable;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.HashMap;
import java.util.Map;
import java.util.function.Function;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.jar.JarOutputStream;

import me.zed_0xff.zombie_buddy.Logger;
import net.bytebuddy.description.type.TypeDescription;
import net.bytebuddy.dynamic.ClassFileLocator;
import net.bytebuddy.dynamic.ClassFileLocator.Compound;
import net.bytebuddy.dynamic.ClassFileLocator.ForClassLoader;
import net.bytebuddy.dynamic.ClassFileLocator.ForJarFile;
import net.bytebuddy.dynamic.ClassFileLocator.Simple;
import net.bytebuddy.jar.asm.Type;
import net.bytebuddy.pool.TypePool;

/**
 * Locator + {@link TypePool} layering for one jar (or test slice). {@link #setClassBytes(String, byte[])} keys and {@link ClassFileLocator#locate} names use the JVM
 * <strong>binary name</strong> ({@link Class#getName()} style, {@code pkg.Outer$Inner}). {@link #m_origPool} is tied to {@link #m_origLocator}; {@link #m_curPool} is recreated
 * whenever overlays change so it stays aligned with {@link #getCurLocator()}. Pools use {@link TypePool.Default.ReaderMode#EXTENDED} so ByteBuddy reads method {@code Code}
 * (incl. {@code LocalVariableTable}) and exposes parameter names on {@link net.bytebuddy.description.method.ParameterDescription}. {@link TypePool.Default#of(ClassFileLocator)}
 * defaults to {@link TypePool.Default.ReaderMode#FAST} ({@code SKIP_CODE}), which skips that metadata aside from {@code MethodParameters} when present.
 */
public class JarContext implements Closeable {
    private static final class NonClosingJarLocator implements ClassFileLocator {
        private final ClassFileLocator delegate;

        NonClosingJarLocator(ClassFileLocator delegate) {
            this.delegate = delegate;
        }

        @Override
        public Resolution locate(String name) throws IOException {
            return delegate.locate(name);
        }

        @Override
        public void close() throws IOException {
            // Caller retains ownership (e.g. external JarFile opened alongside this context).
        }
    }

    private final ClassFileLocator    m_origLocator;
    private final TypePool            m_origPool;
    private final Map<String, byte[]> m_newClassBytes = new HashMap<>(); // className → new class bytes

    private ClassFileLocator          m_curLocator = null;
    private TypePool                  m_curPool = null;
    private final Map<String, String> m_shadowDescriptorMappings = new HashMap<>(); // shadow internal name → target internal name
    private final Map<String, ShadowContext> m_shadowContexts = new HashMap<>(); // target binary name → access metadata

    /**
     * {@link TypePool.Default.ReaderMode#FAST} skips {@code Code}, so {@code LocalVariableTable} names never bind to parameters. {@link TypePool.Default.ReaderMode#EXTENDED}
     * parses bodies ({@code SKIP_FRAMES}) and fills {@link net.bytebuddy.description.method.ParameterDescription} names from debug info.
     */
    private static TypePool createTypePool(ClassFileLocator locator, TypeDescription target) {
        var cache = new TypePool.CacheProvider.Simple();
        // Another mod's injected target has no classpath resource. Scope its description to this patch.
        if (target != null) cache.register(target.getName(), new TypePool.Resolution.Simple(target));
        return new TypePool.Default(cache, locator, TypePool.Default.ReaderMode.EXTENDED);
    }

    private JarContext(ClassFileLocator locator, TypeDescription target) {
        m_origLocator = new Compound(
                locator,
                ForClassLoader.ofSystemLoader(),
                ForClassLoader.of(JarContext.class.getClassLoader())
                );
        // Pool must match m_origLocator: tests pass a Simple locator with one class; nested/referenced types and annotation types resolve via the classloader leg.
        m_origPool = createTypePool(m_origLocator, target);
    }

    /** Closes the delegate {@link ForJarFile} (and thus the {@link JarFile}) when this context is closed. */
    public static JarContext forJar(JarFile jar) {
        return forJar(jar, true);
    }

    /** @param closeJarWithContext if {@code false}, {@link #close()} does not close the underlying {@link JarFile} (caller must close it). */
    public static JarContext forJar(JarFile jar, boolean closeJarWithContext) {
        ClassFileLocator jarLeg = new ForJarFile(jar);
        if (!closeJarWithContext) {
            jarLeg = new NonClosingJarLocator(jarLeg);
        }

        return new JarContext(jarLeg, null);
    }

    public static JarContext forClass(String className, byte[] classBytes) {
        return forClasses(Map.of(className, classBytes));
    }

    public static JarContext forPatch(String className, byte[] classBytes, TypeDescription target) {
        return new JarContext(new Simple(Map.of(className, classBytes)), target);
    }

    /** Keys are JVM binary class names ({@link Class#getName()}). {@link TypePool} resolves strictly from this map plus the class-loader leg; no live {@link JarFile}. */
    public static JarContext forClasses(Map<String, byte[]> binaryNameToBytes) {
        return new JarContext(new Simple(binaryNameToBytes), null);
    }

    @Override
    public void close() throws IOException {
        m_origLocator.close();
        // m_curLocator doesn't need to be closed
    }

    public ClassFileLocator getCurLocator() {
        if (m_newClassBytes.isEmpty()) {
            return m_origLocator;
        }
        if (m_curLocator == null) {
            m_curLocator = new Compound(
                new Simple(m_newClassBytes),
                m_origLocator
            );
        }
        return m_curLocator;
    }

    private TypePool getCurTypePool() {
        if (m_newClassBytes.isEmpty()) {
            return m_origPool;
        }
        if (m_curPool == null) {
            m_curPool = createTypePool(getCurLocator(), null);
        }
        return m_curPool;
    }

    public byte[] getClassBytes(String className) {
        if (m_newClassBytes.containsKey(className)) {
            return m_newClassBytes.get(className);
        }

        try {
            var res = getCurLocator().locate(className);
            if (!res.isResolved()) {
                Logger.once.warn("Failed to locate class bytes for", className);
                return null;
            }
            return res.resolve();
        } catch (IOException e) {
            Logger.once.warn("IOException while locating class bytes for", className, e);
            return null;
        }
    }

    public void setClassBytes(String className, byte[] classBytes) {
        m_newClassBytes.put(className, classBytes);
        m_curLocator = null;
        m_curPool = null;
    }

    public boolean hasNew() {
        return !m_newClassBytes.isEmpty();
    }

    /** Shadow stub internal name ({@code pkg/Outer$Shadow}) → patched target internal name. Populated by {@link me.zed_0xff.zombie_buddy.transformers.bytebuddy.Unshadow#collectShadowDescriptorMappings}. */
    public void putShadowDescriptorMapping(String shadowInternalName, String targetInternalName) {
        if (shadowInternalName == null || targetInternalName == null) {
            return;
        }

        m_shadowDescriptorMappings.put(shadowInternalName, targetInternalName);
    }

    public Map<String, String> shadowDescriptorMappings() {
        return m_shadowDescriptorMappings.isEmpty() ? Map.of() : Map.copyOf(m_shadowDescriptorMappings);
    }

    /** Shadow stub internal → shadow field → target field; aggregated from {@link ShadowContext} entries. */
    public Map<String, Map<String, String>> shadowFieldMappings() {
        return aggregateShadowMappings(ctx -> ctx.shadowFieldMappings());
    }

    /** Shadow stub internal → shadow method → target method; aggregated from {@link ShadowContext} entries. */
    public Map<String, Map<String, String>> shadowMethodMappings() {
        return aggregateShadowMappings(ctx -> ctx.shadowMethodMappings());
    }

    private Map<String, Map<String, String>> aggregateShadowMappings(Function<ShadowContext, Map<String, Map<String, String>>> extract) {
        if (m_shadowContexts.isEmpty()) {
            return Map.of();
        }

        Map<String, Map<String, String>> all = new HashMap<>();
        for (ShadowContext ctx : m_shadowContexts.values()) {
            for (var e : extract.apply(ctx).entrySet()) {
                all.computeIfAbsent(e.getKey(), k -> new HashMap<>()).putAll(e.getValue());
            }
        }

        return Map.copyOf(all);
    }

    public void putShadowContext(String targetBinaryName, ShadowContext ctx) {
        if (targetBinaryName == null || ctx == null) {
            return;
        }

        m_shadowContexts.compute(targetBinaryName, (k, existing) -> {
            if (existing == null) {
                return ctx;
            }

            existing.mergeFrom(ctx);
            return existing;
        });
    }

    public ShadowContext shadowContext(String targetBinaryName) {
        return m_shadowContexts.get(targetBinaryName);
    }

    public Map<String, ShadowContext> shadowContexts() {
        return m_shadowContexts.isEmpty() ? Map.of() : Map.copyOf(m_shadowContexts);
    }

    // writes m_newClassBytes to the given jar
    public void writeTo(String fname) throws IOException {
        try (JarOutputStream jos = new JarOutputStream(new FileOutputStream(fname))) {
            for (var e : m_newClassBytes.entrySet()) {
                JarEntry entry = new JarEntry(e.getKey().replace('.', '/') + ".class");
                jos.putNextEntry(entry);
                jos.write(e.getValue());
                jos.closeEntry();
            }
        }
    }

    /*
     * accepts various forms of type names:
     *  - descriptor: Ljava/lang/String;
     *  - binary name: java.lang.String
     *  - internal name: java/lang/String
     *  - primitive or array descriptor: [I, [Ljava/lang/String;
     */
    public TypeDescription getTypeDesc(String s) {
        return getTypeDesc(s, getCurTypePool());
    }

    public TypeDescription getOrigTypeDesc(String s) {
        return getTypeDesc(s, m_origPool);
    }

    private TypeDescription getTypeDesc(String s, TypePool pool) {
        try {
            if (s == null || s.isEmpty()) {
                throw new IllegalArgumentException("empty type");
            }

            // Field descriptors (reference L…;, arrays [, primitives): TypePool.describe expects a symbolic name, not a raw L…; string.
            if (s.charAt(0) == 'L' && s.endsWith(";")) {
                Type t = Type.getType(s);

                return pool.describe(t.getInternalName().replace('/', '.')).resolve();
            }

            if (s.charAt(0) == '[' || s.length() == 1) {
                Type t = Type.getType(s);

                if (t.getSort() == Type.ARRAY) {
                    return pool.describe(t.getDescriptor()).resolve();
                }

                return pool.describe(t.getClassName()).resolve();
            }

            // internal name: java/lang/String
            if (s.indexOf('/') >= 0) {
                return pool.describe(s.replace('/', '.')).resolve();
            }

            // binary name: java.lang.String
            return pool.describe(s).resolve();
        } catch (Exception e) {
            if (Logger.once.warn("Failed to resolve type", s, e.getMessage())) {
                Logger.printStackTrace(e, 10);
            }
            return null;
        }
    }
}
