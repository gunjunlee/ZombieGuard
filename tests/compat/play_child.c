// Harmless stand-in for the game process. Verify the Play arguments and wait for Stop.
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    const char *mod = "Test Mod";
    if (argc != 5 || strcmp(argv[1], "play-ui") || strcmp(argv[2], "13") ||
        strcmp(argv[3], "auto") || strlen(argv[4]) < strlen(mod) ||
        strcmp(argv[4] + strlen(argv[4]) - strlen(mod), mod))
        return 2;
    return getchar() == EOF && feof(stdin) ? 0 : 3;
}
