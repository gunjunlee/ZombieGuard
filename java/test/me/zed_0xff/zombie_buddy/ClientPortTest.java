package me.zed_0xff.zombie_buddy;

import org.junit.jupiter.api.Test;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.*;

import static org.junit.jupiter.api.Assertions.*;

class ClientPortTest {
    @Test
    void onlyTheChosenAddressAndPortCanUseTheRelay() throws Exception {
        String ip = "192.0.2.1";
        assertEquals(ip, ClientPort.resolve(ip, 16261, ip, 16261, 0).getHostAddress());
        assertTrue(ClientPort.resolve(ip, 16261, ip, 16261, 52001).isLoopbackAddress());
        for (String other : new String[]{"192.0.2.2", "example.org", "127.0.0.1"})
            assertThrows(java.net.UnknownHostException.class, () -> ClientPort.resolve(other, 16261, ip, 16261, 52001));
        assertThrows(java.net.UnknownHostException.class, () -> ClientPort.resolve(ip, 16262, ip, 16261, 52001));
    }

    @Test
    void clientUsesLocalRelayAndKeepsServerCodeIntact() throws Exception {
        assertThrows(IllegalArgumentException.class, () -> new ClientPort(0, "192.0.2.1", 16261, 0));
        var patch = new ClientPort(52134, "192.0.2.1", 16261, 52001);
        String engine = "zombie/core/raknet/UdpEngine";
        byte[] bytes;
        try (var in = getClass().getResourceAsStream("/" + engine + ".class")) {
            assertNotNull(in);
            bytes = in.readAllBytes();
        }
        assertNull(patch.transform(null, "unrelated", null, null, bytes));
        var node = new ClassNode();
        new ClassReader(patch.transform(null, engine, null, null, bytes)).accept(node, 0);
        int clients = 0, servers = 0, routes = 0;
        for (var method : node.methods) {
            for (var insn : method.instructions) {
                if (!(insn instanceof MethodInsnNode call)) continue;
                if (call.name.equals("SetClientPort")) {
                    assertEquals("<init>", method.name);
                    assertEquals(52134, ((LdcInsnNode) call.getPrevious()).cst);
                    var bind = (MethodInsnNode) call.getPrevious().getPrevious();
                    assertEquals("SetServerIP", bind.name);
                    assertEquals("127.0.0.1", ((LdcInsnNode) bind.getPrevious()).cst);
                    clients++;
                } else if (call.name.equals("resolve") && call.owner.endsWith("/ClientPort")) {
                    assertEquals("Connect", method.name);
                    assertEquals(52001, ((LdcInsnNode) call.getNext()).cst);
                    assertEquals(2, ((VarInsnNode) call.getNext().getNext()).var);
                    routes++;
                } else if (call.name.equals("SetServerPort")) {
                    assertEquals(Opcodes.ILOAD, call.getPrevious().getOpcode());
                    servers++;
                }
            }
        }
        assertEquals(1, clients);
        assertEquals(1, servers);
        assertEquals(1, routes);
    }
}
