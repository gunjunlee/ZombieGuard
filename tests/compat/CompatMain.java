package compat;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeTransform;
import java.lang.reflect.Field;
import java.lang.reflect.Method;

/** Standalone compatibility checks: reflection, JDK classfile API, JNI, and test-agent output. */
public final class CompatMain {
    private CompatMain() {}

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new AssertionError(message);
        }
    }

    private static byte[] rewriteValue(byte[] original, int value) {
        ClassFile cf = ClassFile.of();
        ClassModel model = cf.parse(original);
        CodeTransform dropAll = (builder, element) -> {};
        CodeTransform replacement = dropAll.andThen(
            CodeTransform.endHandler(builder -> {
                builder.sipush(value);
                builder.ireturn();
            }));
        return cf.transformClass(model,
            ClassTransform.transformingMethodBodies(
                method -> method.methodName().stringValue().equals("value"),
                replacement));
    }

    public static void main(String[] args) throws Exception {
        String mode = args.length > 0 ? args[0] : "base";
        if ("guard".equals(mode)) {
            System.out.println("COMPAT_MAIN");
            return;
        }
        if ("agent".equals(mode)) {
            int value = new CompatTarget().value();
            check(value == 4242, "test agent transform expected 4242, got " + value);
            System.out.println("COMPAT_AGENT_OK value=" + value);
            return;
        }

        // Vanilla behavior and reflection into private members.
        check(new CompatTarget().value() == 1, "vanilla value expected 1");
        Field secretField = CompatTarget.class.getDeclaredField("secret");
        secretField.setAccessible(true);
        Method secretMethod = CompatTarget.class.getDeclaredMethod("secretMethod");
        secretMethod.setAccessible(true);
        CompatTarget target = new CompatTarget();
        check(((Integer) secretField.get(target)) == 7, "reflection private field");
        check(((Integer) secretMethod.invoke(target)) == 14, "reflection private method");

        // JDK classfile API: inspect and rewrite a class without online dependencies.
        byte[] original = CompatTarget.class.getResourceAsStream("/compat/CompatTarget.class").readAllBytes();
        ClassModel model = ClassFile.of().parse(original);
        check("compat/CompatTarget".equals(model.thisClass().asInternalName()), "classfile class name");
        check(model.methods().stream().anyMatch(m -> m.methodName().stringValue().equals("value")), "classfile method");
        check(model.fields().stream().anyMatch(f -> f.fieldName().stringValue().equals("secret")), "classfile field");
        byte[] rewritten = rewriteValue(original, 777);
        check(ClassFile.of().verify(rewritten).isEmpty(), "classfile verify");
        class BytesLoader extends ClassLoader {
            Class<?> define(byte[] bytes) {
                return defineClass("compat.CompatTarget", bytes, 0, bytes.length);
            }
        }
        Class<?> rewrittenClass = new BytesLoader().define(rewritten);
        Object rewrittenInstance = rewrittenClass.getDeclaredConstructor().newInstance();
        check(((Integer) rewrittenClass.getMethod("value").invoke(rewrittenInstance)) == 777,
            "classfile rewritten value");

        // JNI native arithmetic.
        check(NativeMath.add(20, 22) == 42, "native add expected 42");
        System.out.println("BASE_OK reflection=ok classfile-api=ok jni-add=42");
    }
}
