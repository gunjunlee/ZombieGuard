package compat;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeTransform;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/** Harmless standalone test agent; does not touch or bypass production SandboxGuard. */
public final class CompatAgent {
    private CompatAgent() {}

    public static void premain(String agentArgs, Instrumentation inst) {
        inst.addTransformer(new ClassFileTransformer() {
            @Override
            public byte[] transform(Module module, ClassLoader loader, String className,
                                    Class<?> classBeingRedefined, ProtectionDomain protectionDomain,
                                    byte[] classfileBuffer) {
                if (!"compat/CompatTarget".equals(className)) {
                    return null;
                }
                ClassFile cf = ClassFile.of();
                ClassModel model = cf.parse(classfileBuffer);
                CodeTransform dropAll = (builder, element) -> {};
                CodeTransform replacement = dropAll.andThen(
                    CodeTransform.endHandler(builder -> {
                        builder.sipush(4242);
                        builder.ireturn();
                    }));
                byte[] out = cf.transformClass(model,
                    ClassTransform.transformingMethodBodies(
                        method -> method.methodName().stringValue().equals("value"),
                        replacement));
                System.out.println("[compat-agent] transformed " + className);
                return out;
            }
        });
        System.out.println("[compat-agent] premain installed");
    }
}
