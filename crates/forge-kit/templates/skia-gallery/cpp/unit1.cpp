// Event handlers of Form1 (unit1.rfm), and the code that creates the form.
#include "unit1.hpp"

#include <string>

#include <ccl.h>
#include <ccl_classes.h>

#include "unit1_rfm.h"  // unit1_rfm: the form's text, made from unit1.rfm by the build

// Handles `OnClick` of FilledButton: counts in the app bar.
void Form1::FilledButtonClick(CclId /*sender*/) {
    ++clicks;
    const std::string text = "Filled clicked " + std::to_string(clicks) + "x";
    ccl_set_str(app, appBar, "Caption", text.c_str());
}

// Handles `OnChange` of DarkSwitch: the Material look, dark or light.
void Form1::DarkSwitchChange(CclId /*sender*/) {
    bool on = false;
    ccl_get_bool(app, darkSwitch, "On", &on);
    ccl_material_dark(app, on ? 1 : 0);
}

// Handles `OnSelect` of Nav: the page's name in the app bar.
void Form1::NavSelect(CclId /*sender*/, CclArgs* args) {
    static const char* const pages[] = {"Material", "Modern", "Classic", "Data", "Dialogs"};
    int64_t i = 0;
    ccl_args_get_int(args, "Value", &i);
    if (i >= 0 && i < 5) ccl_set_str(app, appBar, "Caption", pages[i]);
}

// Callbacks must not throw; each calls the method of the Form1 it was bound with.
static void on_FilledButtonClick(CclApp*, CclId sender, CclArgs*, void* user) { static_cast<Form1*>(user)->FilledButtonClick(sender); }
static void on_DarkSwitchChange(CclApp*, CclId sender, CclArgs*, void* user) { static_cast<Form1*>(user)->DarkSwitchChange(sender); }
static void on_NavSelect(CclApp*, CclId sender, CclArgs* args, void* user) { static_cast<Form1*>(user)->NavSelect(sender, args); }

bool create_form1(CclApp* app, Form1& f) {
    f.app = app;
    if (ccl_register_all(app) < 0) return false;
    if (ccl_register_method(app, "FilledButtonClick", on_FilledButtonClick, &f, nullptr) < 0) return false;
    if (ccl_register_method(app, "DarkSwitchChange", on_DarkSwitchChange, &f, nullptr) < 0) return false;
    if (ccl_register_method(app, "NavSelect", on_NavSelect, &f, nullptr) < 0) return false;
    if (ccl_load_form(app, unit1_rfm, &f.form) < 0) return false;
    f.appBar = ccl_find(app, f.form, "AppBar");
    f.darkSwitch = ccl_find(app, f.form, "DarkSwitch");
    return f.appBar != CCL_NONE && f.darkSwitch != CCL_NONE;
}
