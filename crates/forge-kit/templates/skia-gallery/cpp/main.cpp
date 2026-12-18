// The program: makes the application on the Skia widgetset, creates the form and runs.
#include <cstdio>

#include <ccl.h>

#include "unit1.hpp"

int main() {
    CclApp* app = ccl_app_new(0, "skia");  // "skia": the Skia widgetset (the runtime is built with it); the Material look is installed
    if (!app) {
        std::fprintf(stderr, "CCL: %s\n", ccl_last_error());
        return 1;
    }
    static Form1 form1;  // lives as long as the program: the handlers point to it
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
