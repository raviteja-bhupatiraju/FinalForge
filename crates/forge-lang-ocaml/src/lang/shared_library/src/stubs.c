/* The C side of the library: every function of include/$ID.h calls the OCaml function that
 * exports.ml registered under the same name (Callback.register / caml_named_value).
 *
 * Rules that keep it safe (OCaml manual, "Interfacing C with OCaml"):
 *   - An OCaml value held in a C variable across an allocation must be a CAMLlocal, or the
 *     garbage collector may move or free it. Every function that allocates uses CAMLparam0 and
 *     CAMLlocal.
 *   - Arrays from the caller are wrapped, not copied, as Bigarrays that do not own the memory
 *     (no CAML_BA_MANAGED): valid during the call only, never stored by the OCaml code.
 *   - Strings and handles returned to the caller are malloc'ed here, never OCaml memory.
 */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <caml/alloc.h>
#include <caml/bigarray.h>
#include <caml/callback.h>
#include <caml/fail.h>
#include <caml/memory.h>
#include <caml/mlvalues.h>

#include "$ID.h"

#ifdef _WIN32
#define API __declspec(dllexport)
#else
#define API __attribute__((visibility("default")))
#endif

static const value* registered(const char* name) {
    const value* f = caml_named_value(name);
    if (f == NULL) caml_fatal_error("%s is not registered: call $ID_init first", name);
    return f;
}

/* The result of a *_exn callback; an exception is fatal (the exports never raise). */
static value checked(const char* name, value result) {
    if (Is_exception_result(result)) caml_fatal_error("uncaught OCaml exception in %s", name);
    return result;
}

#define CALL1(name, a) checked(name, caml_callback_exn(*registered(name), (a)))
#define CALL2(name, a, b) checked(name, caml_callback2_exn(*registered(name), (a), (b)))

static value bytes_view(const void* p, size_t n) {
    static const uint8_t none[1] = {0};
    return caml_ba_alloc_dims(CAML_BA_UINT8 | CAML_BA_C_LAYOUT, 1, (void*)(n ? p : none), (intnat)n);
}

static value floats_view(const double* p, size_t n) {
    static const double none[1] = {0};
    return caml_ba_alloc_dims(CAML_BA_FLOAT64 | CAML_BA_C_LAYOUT, 1, (void*)(n ? p : none), (intnat)n);
}

static int started = 0; /* 0: not started, 1: running, 2: stopped */

API int $ID_init(void) {
    if (started == 2) return 1;
    if (started == 0) {
        static char name[] = "$ID";
        char* argv[] = {name, NULL};
        caml_startup(argv);
        started = 1;
    }
    return 0;
}

API void $ID_shutdown(void) {
    if (started == 1) {
        caml_shutdown();
        started = 2;
    }
}

API uint32_t $ID_version(void) {
    return (uint32_t)Long_val(CALL1("$ID_version", Val_unit));
}

API int64_t $ID_add(int64_t a, int64_t b) {
    CAMLparam0();
    CAMLlocal2(x, y);
    x = caml_copy_int64(a);
    y = caml_copy_int64(b);
    int64_t sum = Int64_val(CALL2("$ID_add", x, y));
    CAMLreturnT(int64_t, sum);
}

API uint64_t $ID_fib(uint32_t n) {
    return (uint64_t)Int64_val(CALL1("$ID_fib", Val_long(n)));
}

API uint32_t $ID_checksum(const uint8_t* data, size_t len) {
    CAMLparam0();
    CAMLlocal1(view);
    view = bytes_view(data, len);
    uint32_t sum = (uint32_t)Long_val(CALL1("$ID_checksum", view));
    CAMLreturnT(uint32_t, sum);
}

API size_t $ID_word_count(const char* utf8, size_t len) {
    CAMLparam0();
    CAMLlocal1(view);
    view = bytes_view(utf8, len);
    size_t words = (size_t)Long_val(CALL1("$ID_word_count", view));
    CAMLreturnT(size_t, words);
}

API int $ID_stats(const double* values, size_t count, $ID_Stats* out) {
    if (values == NULL || out == NULL) return 2;
    CAMLparam0();
    CAMLlocal2(in, result);
    in = floats_view(values, count);
    result = floats_view(&out->min, 3); /* min, max, mean are 3 consecutive doubles */
    int code = (int)Long_val(CALL2("$ID_stats", in, result));
    CAMLreturnT(int, code);
}

/* A counter handle is a malloc'ed cell holding the key of the counter in exports.ml. */
struct $ID_Counter {
    intnat id;
};

API $ID_Counter* $ID_counter_new(int64_t start) {
    $ID_Counter* cell = malloc(sizeof *cell);
    if (cell == NULL) return NULL;
    CAMLparam0();
    CAMLlocal1(first);
    first = caml_copy_int64(start);
    cell->id = Long_val(CALL1("$ID_counter_new", first));
    CAMLreturnT($ID_Counter*, cell);
}

API int64_t $ID_counter_next($ID_Counter* counter) {
    if (counter == NULL) return 0;
    return Int64_val(CALL1("$ID_counter_next", Val_long(counter->id)));
}

API void $ID_counter_free($ID_Counter* counter) {
    if (counter == NULL) return;
    CALL1("$ID_counter_free", Val_long(counter->id));
    free(counter);
}

API char* $ID_greet(const char* name) {
    CAMLparam0();
    CAMLlocal2(arg, greeting);
    arg = caml_copy_string(name != NULL ? name : "world");
    greeting = CALL1("$ID_greet", arg);
    size_t len = caml_string_length(greeting);
    char* copy = malloc(len + 1);
    if (copy != NULL) {
        memcpy(copy, String_val(greeting), len);
        copy[len] = '\0';
    }
    CAMLreturnT(char*, copy);
}

API void $ID_string_free(char* s) {
    free(s);
}
