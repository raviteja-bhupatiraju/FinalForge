// The Android entry point: libccl.so is the activity; it loads this library (libapp.so) and calls ccl_app_main().
#include <cstdio>

#include <ccl.h>

#include "unit1.hpp"

extern "C" int ccl_app_main(void) {
    CclApp* app = ccl_app_new(0, "skia");
    if (!app) {
        std::fprintf(stderr, "CCL: %s\n", ccl_last_error());
        return 1;
    }
    static Form1 form1;
    if (!create_form1(app, form1)) {
        std::fprintf(stderr, "CCL: %s\n", ccl_last_error());
        ccl_app_free(app);
        return 1;
    }
    ccl_show_form(app, form1.form);
    const int status = ccl_run(app);
    ccl_app_free(app);
    return status < 0 ? 1 : 0;
}
