// Harmless stand-in for the game process. Verify the Play arguments and wait for Stop.
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    const char *mod = "Test Mod";
    if (argc != 6 || strcmp(argv[1], "play-ui") || strcmp(argv[2], "--allow-unsigned-mods") ||
        strcmp(argv[3], "13") || strcmp(argv[4], "auto") || strlen(argv[5]) < strlen(mod) ||
        strcmp(argv[5] + strlen(argv[5]) - strlen(mod), mod))
        return 2;
    puts("ZG_COPY 7ZWc6riAIOyYpOulmCDrs7Xsgqw=");
    fflush(stdout);
    return getchar() == EOF && feof(stdin) ? 0 : 3;
}
