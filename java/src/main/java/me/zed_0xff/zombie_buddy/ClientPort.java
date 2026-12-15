package me.zed_0xff.zombie_buddy;

import java.lang.instrument.ClassFileTransformer;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.security.ProtectionDomain;
import org.objectweb.asm.*;
import zombie.network.Server;
import zombie.savefile.AccountDBHelper;

/** Keep the real server identity in the UI and saves. The OS enforces the destination. */
public record ClientPort(int port, String ip, int serverPort, int relay) implements ClassFileTransformer {
    public ClientPort {
        if (port < 1024 || port > 65535 || (relay != 0 && (relay < 1024 || relay > 65535)))
            throw new IllegalArgumentException("Invalid session port");
    }

    void addServer() {
        var server = new Server();
        server.setName(ip + ":" + serverPort);
        server.setIp(ip);
        server.setPort(serverPort);
        AccountDBHelper.getInstance().saveNewServer(server);
    }

    // Called inside UdpEngine's normal unknown-host handler. Never redirect a different
    // server's login to the approved server, or resolve a mod-supplied hostname.
    public static InetAddress resolve(String host, int requested, String ip, int allowed, int relay)
            throws UnknownHostException {
        if (!ip.equals(host) || requested != allowed) throw new UnknownHostException();
        return InetAddress.getByName(relay == 0 ? ip : "127.0.0.1");
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> type, ProtectionDomain domain, byte[] bytes) {
        if (!"zombie/core/raknet/UdpEngine".equals(name)) return null;
        ClassReader reader = new ClassReader(bytes);
        ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
        reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
            @Override
            public MethodVisitor visitMethod(int access, String method, String desc, String signature, String[] exceptions) {
                MethodVisitor out = super.visitMethod(access, method, desc, signature, exceptions);
                boolean connect = method.equals("Connect") && desc.equals("(Ljava/lang/String;ILjava/lang/String;Z)V");
                if (!connect && !method.equals("<init>")) return out;
                return new MethodVisitor(Opcodes.ASM9, out) {
                    @Override
                    public void visitMethodInsn(int op, String owner, String call, String descriptor, boolean itf) {
                        if (connect && op == Opcodes.INVOKESTATIC && owner.equals("java/net/InetAddress")
                                && call.equals("getByName") && descriptor.equals("(Ljava/lang/String;)Ljava/net/InetAddress;")) {
                            super.visitVarInsn(Opcodes.ILOAD, 2);
                            super.visitLdcInsn(ip);
                            super.visitLdcInsn(serverPort);
                            super.visitLdcInsn(relay);
                            super.visitMethodInsn(op, Type.getInternalName(ClientPort.class), "resolve",
                                    "(Ljava/lang/String;ILjava/lang/String;II)Ljava/net/InetAddress;", false);
                            if (relay != 0) {
                                super.visitLdcInsn(relay);
                                super.visitVarInsn(Opcodes.ISTORE, 2);
                            }
                            return;
                        }
                        if (!connect && op == Opcodes.INVOKEVIRTUAL && owner.equals("zombie/core/raknet/RakNetPeerInterface")
                                && call.equals("SetClientPort") && descriptor.equals("(I)V")) {
                            super.visitInsn(Opcodes.POP);
                            if (relay != 0) {
                                super.visitInsn(Opcodes.DUP);
                                super.visitLdcInsn("127.0.0.1");
                                super.visitMethodInsn(op, owner, "SetServerIP", "(Ljava/lang/String;)V", false);
                            }
                            super.visitLdcInsn(port);
                        }
                        super.visitMethodInsn(op, owner, call, descriptor, itf);
                    }
                };
            }
        }, 0);
        return writer.toByteArray();
    }
}
