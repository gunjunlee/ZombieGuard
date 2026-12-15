#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#include <jni.h>
#include <stdio.h>

static jint fail(JNIEnv *env, const char *message) {
    jclass error = (*env)->FindClass(env, "java/lang/AssertionError");
    if (error != NULL) (*env)->ThrowNew(env, error, message);
    return 0;
}

// A working GPU and successful draw calls can still leave a 0x0 window.
static BOOL windowOnScreen(void) {
    NSApplication *app = [NSApplication sharedApplication];
    [app finishLaunching];
    NSPanel *panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 320, 180)
        styleMask:NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:NO];
    [panel center];
    [panel orderFrontRegardless];
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:3];
    while (limit.timeIntervalSinceNow > 0) {
        NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny
            untilDate:[NSDate dateWithTimeIntervalSinceNow:0.05] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [app sendEvent:event];
        [app updateWindows];
        NSArray *rows = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionIncludingWindow, (CGWindowID)panel.windowNumber));
        NSDictionary *row = rows.firstObject;
        NSDictionary *bounds = row[(id)kCGWindowBounds];
        if ([row[(id)kCGWindowIsOnscreen] boolValue] &&
            [bounds[@"Width"] intValue] >= 320 && [bounds[@"Height"] intValue] >= 180) {
            [panel orderOut:nil];
            return YES;
        }
    }
    return NO;
}

JNIEXPORT jint JNICALL Java_compat_NativeMath_add(JNIEnv *env, jclass cls, jint a, jint b) {
    (void)cls;
    @autoreleasepool {
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) return fail(env, "Metal device unavailable");
        id<MTLCommandQueue> queue = [device newCommandQueue];
        if (!queue) return fail(env, "Metal command queue unavailable");

        NSString *source =
            @"#include <metal_stdlib>\n"
             "using namespace metal;\n"
             "kernel void add_kernel(device const int *in [[buffer(0)]],\n"
             "                       device int *out [[buffer(1)]],\n"
             "                       uint gid [[thread_position_in_grid]]) {\n"
             "    if (gid == 0) out[0] = in[0] + in[1];\n"
             "}\n";
        NSError *error = nil;
        id<MTLLibrary> library = [device newLibraryWithSource:source options:nil error:&error];
        if (!library) return fail(env, "Metal shader compilation failed");
        id<MTLFunction> function = [library newFunctionWithName:@"add_kernel"];
        if (!function) return fail(env, "Metal shader function unavailable");
        id<MTLComputePipelineState> pipeline =
            [device newComputePipelineStateWithFunction:function error:&error];
        if (!pipeline) return fail(env, "Metal compute pipeline unavailable");

        id<MTLBuffer> input = [device newBufferWithLength:2 * sizeof(int)
                                                   options:MTLResourceStorageModeShared];
        id<MTLBuffer> output = [device newBufferWithLength:sizeof(int)
                                                    options:MTLResourceStorageModeShared];
        if (!input || !output) return fail(env, "Metal buffer allocation failed");
        int *in = (int *)[input contents];
        int *out = (int *)[output contents];
        if (!in || !out) return fail(env, "Metal buffer mapping failed");
        in[0] = (int)a;
        in[1] = (int)b;
        out[0] = 0;

        id<MTLCommandBuffer> command = [queue commandBuffer];
        id<MTLComputeCommandEncoder> encoder = [command computeCommandEncoder];
        if (!command || !encoder) return fail(env, "Metal command encoder unavailable");
        [encoder setComputePipelineState:pipeline];
        [encoder setBuffer:input offset:0 atIndex:0];
        [encoder setBuffer:output offset:0 atIndex:1];
        [encoder dispatchThreadgroups:MTLSizeMake(1, 1, 1)
                threadsPerThreadgroup:MTLSizeMake(1, 1, 1)];
        [encoder endEncoding];
        [command commit];
        [command waitUntilCompleted];
        if (command.status != MTLCommandBufferStatusCompleted)
            return fail(env, "Metal command failed");
        if (command.error != nil)
            return fail(env, "Metal command reported an error");

        jint result = (jint)out[0];
        fprintf(stdout, "METAL_COMPUTE_OK\n");
        fflush(stdout);
        if (!windowOnScreen()) return fail(env, "WindowServer did not show the test window");
        fprintf(stdout, "WINDOW_ONSCREEN_OK\n");
        return result;
    }
}
