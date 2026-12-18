/* cgo glue: C function pointers for CCL's callbacks, which call the Go
 * functions exported from ccl.go with the callback's `user` pointer as a
 * runtime/cgo handle (a uintptr_t, never a Go pointer). */
#include <stdint.h>
#include "ccl.h"
#include "_cgo_export.h"

static void event_tramp(CclApp *app, CclId sender, CclArgs *args, void *user) {
    cclgoEvent(app, sender, args, (uintptr_t)user);
}
static void free_tramp(void *user) { cclgoFree((uintptr_t)user); }
static void job_tramp(CclApp *app, void *user) { cclgoJob(app, (uintptr_t)user); }
static void progress_tramp(CclApp *app, int64_t value, const char *text, void *user) {
    cclgoProgress(app, value, (char *)text, (uintptr_t)user);
}
static void work_tramp(void *user) { cclgoWork((uintptr_t)user); }
static void done_tramp(CclApp *app, void *user) { cclgoDone(app, (uintptr_t)user); }

int32_t cclgo_register_method(CclApp *app, const char *method, uintptr_t h) {
    return ccl_register_method(app, method, event_tramp, (void *)h, free_tramp);
}
int32_t cclgo_bind_event(CclApp *app, CclId id, const char *event, uintptr_t h) {
    return ccl_bind_event(app, id, event, event_tramp, (void *)h, free_tramp);
}
int32_t cclgo_sender_queue(const CclSender *s, uintptr_t h) {
    return ccl_sender_queue(s, job_tramp, (void *)h);
}
CclProgress *cclgo_progress_new(CclApp *app, uintptr_t h) {
    return ccl_progress_new(app, progress_tramp, (void *)h, free_tramp);
}
int32_t cclgo_run_background(CclApp *app, uintptr_t h) {
    return ccl_run_background(app, work_tramp, done_tramp, (void *)h);
}
