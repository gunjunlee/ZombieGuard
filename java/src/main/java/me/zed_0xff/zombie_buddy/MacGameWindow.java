package me.zed_0xff.zombie_buddy;

import java.nio.file.Path;
import org.lwjgl.glfw.GLFW;
import org.lwjgl.glfw.GLFWNativeCocoa;
import org.lwjgl.glfw.GLFWPreeditCallback;
import org.lwjgl.system.JNI;
import org.lwjgl.system.MemoryStack;
import org.lwjgl.system.MemoryUtil;
import org.lwjgl.system.macosx.ObjCRuntime;
import org.lwjglx.opengl.Display;
import zombie.GameWindow;
import zombie.core.Core;
import static org.lwjgl.system.macosx.ObjCRuntime.objc_getClass;
import static org.lwjgl.system.macosx.ObjCRuntime.sel_registerName;

/** Runs on the game's first thread once GLFW has created its Cocoa window. */
final class MacGameWindow {
    private static final long SEND = ObjCRuntime.getLibrary().getFunctionAddress("objc_msgSend");
    // Marked text makes Cocoa swallow subsequent movement keys. Let the game
    // keep composing in actual text fields. Reset also emits an empty preedit.
    private static final GLFWPreeditCallback PREEDIT = GLFWPreeditCallback.create(
            (window, length, text, blocks, sizes, focused, caret) -> {
                if (length > 0 && GameWindow.isIngameState() && !Core.getInstance().isDoingTextEntry())
                    GLFW.glfwResetPreeditText(window);
            });

    private static long get(long receiver, String selector) {
        return JNI.invokePPP(receiver, sel_registerName(selector), SEND);
    }

    private static long get(long receiver, String selector, long arg) {
        return JNI.invokePPPP(receiver, sel_registerName(selector), arg, SEND);
    }

    private static void observe(long sender, String name, long receiver, String action) {
        long center = get(objc_getClass("NSNotificationCenter"), "defaultCenter");
        try (var stack = MemoryStack.stackPush()) {
            long notification = get(objc_getClass("NSString"), "stringWithUTF8String:",
                    MemoryUtil.memAddress(stack.UTF8(name)));
            JNI.invokePPPPPPV(center, sel_registerName("addObserver:selector:name:object:"),
                    receiver, sel_registerName(action), notification, sender, SEND);
        }
    }

    static void install() {
        long display = Display.getWindow();
        if (display == 0) return;
        var previous = GLFW.glfwSetPreeditCallback(display, PREEDIT);
        if (previous != null && previous.address() != PREEDIT.address())
            GLFW.glfwSetPreeditCallback(display, previous);

        installCocoa(display);
    }

    static void installCocoa(long display) {
        if (SEND == 0) return;
        long window = GLFWNativeCocoa.glfwGetCocoaWindow(display);
        if (window == 0) return;
        long app = get(objc_getClass("NSApplication"), "sharedApplication");
        // A minimized fullscreen window can leave the app active. Give the Dock
        // an unhide action that also restores GLFW's window and keyboard focus.
        observe(window, "NSWindowDidMiniaturizeNotification", app, "hide:");
        observe(app, "NSApplicationDidUnhideNotification", window, "deminiaturize:");
        // The headless JVM doesn't apply -Xdock:icon. Use the installed game's own image.
        var icon = Path.of("..", "Resources", "Project Zomboid.icns").toAbsolutePath().normalize();
        try (var stack = MemoryStack.stackPush()) {
            long file = get(objc_getClass("NSString"), "stringWithUTF8String:",
                    MemoryUtil.memAddress(stack.UTF8(icon.toString())));
            long image = get(get(objc_getClass("NSImage"), "alloc"), "initWithContentsOfFile:", file);
            if (image != 0) {
                JNI.invokePPPV(app, sel_registerName("setApplicationIconImage:"), image, SEND);
                JNI.invokePPV(image, sel_registerName("release"), SEND);
            }
        }
        // GLFW's fullscreen window has no title-bar button for performMiniaturize: to press.
        long menu = get(app, "windowsMenu");
        long count = get(menu, "numberOfItems");
        long minimize = sel_registerName("miniaturize:");
        for (long i = 0; i < count; i++) {
            long item = get(menu, "itemAtIndex:", i);
            long action = get(item, "action");
            if (action == sel_registerName("performMiniaturize:") || action == minimize) {
                JNI.invokePPPV(item, sel_registerName("setTarget:"), window, SEND);
                JNI.invokePPPV(item, sel_registerName("setAction:"), minimize, SEND);
                break;
            }
        }
    }
}
