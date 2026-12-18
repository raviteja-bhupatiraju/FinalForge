/* The C interface of $ID (keep it in step with src/lib.rs). */
#ifndef $GUARD_H
#define $GUARD_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int32_t add(int32_t a, int32_t b);
char *greeting(const char *name);
void free_string(char *s);

#ifdef __cplusplus
}
#endif

#endif
