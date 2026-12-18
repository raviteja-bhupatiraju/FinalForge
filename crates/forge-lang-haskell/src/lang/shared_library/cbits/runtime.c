/* Starts and stops the GHC runtime system for hosts that are not Haskell programs. */
#include <HsFFI.h>
#include <stddef.h>

/* 0: not started, 1: running, 2: stopped (GHC cannot restart after hs_exit). */
static int state = 0;

int $ID_init(void) {
    if (state == 2) return 1;
    if (state == 0) {
        static char name[] = "$ID";
        static char* args[] = {name, NULL};
        char** argv = args;
        int argc = 1;
        hs_init(&argc, &argv);
        state = 1;
    }
    return 0;
}

void $ID_shutdown(void) {
    if (state == 1) {
        hs_exit();
        state = 2;
    }
}
