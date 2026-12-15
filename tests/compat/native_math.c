#include <jni.h>

JNIEXPORT jint JNICALL Java_compat_NativeMath_add(JNIEnv *env, jclass cls, jint a, jint b) {
    (void)env;
    (void)cls;
    return a + b;
}
