// Form1 (unit1.rfm): the Skia / Material gallery and its event handlers.
#pragma once

#include <ccl.h>

struct Form1 {
    CclApp* app = nullptr;
    CclId form = CCL_NONE;
    CclId appBar = CCL_NONE;
    CclId darkSwitch = CCL_NONE;
    int clicks = 0;

    // Event handlers, named as in the .rfm.
    void FilledButtonClick(CclId sender);
    void DarkSwitchChange(CclId sender);
    void NavSelect(CclId sender, CclArgs* args);
};

// Registers every class (the gallery shows the whole control set), binds the handlers and loads the form.
bool create_form1(CclApp* app, Form1& f);
