/*
 * ccl_stubs.c - OCaml's hand-written C stubs over CCL's C ABI (bindings/capi/include/ccl.h).
 *
 * Linked statically with libccl like Nim and Zig programs do; nothing is loaded at run time.
 * Conventions: the app is an OCaml int (the CclApp pointer), a component or args pointer is an int
 * too, component ids are ints (CCL_NONE is -1), strings are copied before the next call.
 * A negative status raises Ccl.App.Error (code, message) through the callback "ccl.error".
 * Callbacks into OCaml (events, methods) go through one trampoline; the OCaml side catches
 * every exception, so nothing unwinds into Rust.
 */
#include <stdlib.h>
#include <string.h>
#include <caml/mlvalues.h>
#include <caml/memory.h>
#include <caml/alloc.h>
#include <caml/callback.h>
#include <caml/fail.h>
#include "ccl.h"
#include "ccl_ml.h"

#define App(v) ((CclApp *)Long_val(v))
#define Args(v) ((CclArgs *)Long_val(v))
#define Id(v) ((CclId)Long_val(v))
#define OfId(i) Val_long((intnat)(i))

void ccl_ml_fail(int32_t status) {
    const value *f = caml_named_value("ccl.error");
    const char *m = ccl_last_error();
    if (f == NULL) caml_failwith(m ? m : "ccl error");
    caml_callback2(*f, Val_int(status), caml_copy_string(m ? m : ""));
    caml_failwith("ccl error");
}

#define CHECK(st) do { int32_t s__ = (st); if (s__ < 0) ccl_ml_fail(s__); } while (0)

/* ---- values (Ccl.App.value: Nil | Bool | Int | Float | Str | Color | Ref | List | Rect | Point) ---- */

/* Fills `out` from OCaml value `v`; *own gets a malloc'd string to free after the call (or NULL). */
static void to_ccl(value v, CclValue *out, char **own) {
    memset(out, 0, sizeof *out);
    *own = NULL;
    out->kind = CCL_V_NIL;
    if (Is_long(v)) return;
    switch (Tag_val(v)) {
    case 0: out->kind = CCL_V_BOOL; out->b = Bool_val(Field(v, 0)); break;
    case 1: out->kind = CCL_V_INT; out->i = Long_val(Field(v, 0)); break;
    case 2: out->kind = CCL_V_FLOAT; out->f = Double_val(Field(v, 0)); break;
    case 3: out->kind = CCL_V_STR; out->s = String_val(Field(v, 0)); break;
    case 4: out->kind = CCL_V_COLOR; out->i = Long_val(Field(v, 0)); break;
    case 5: out->kind = CCL_V_REF; out->i = Long_val(Field(v, 0)); break;
    case 6: {
        size_t len = 1;
        value l;
        for (l = Field(v, 0); Is_block(l); l = Field(l, 1)) len += caml_string_length(Field(l, 0)) + 1;
        char *buf = malloc(len), *p = buf;
        for (l = Field(v, 0); Is_block(l); l = Field(l, 1)) {
            size_t n = caml_string_length(Field(l, 0));
            memcpy(p, String_val(Field(l, 0)), n);
            p += n;
            if (Is_block(Field(l, 1))) *p++ = '\n';
        }
        *p = 0;
        out->kind = CCL_V_LIST; out->s = buf; *own = buf;
        break;
    }
    case 7: out->kind = CCL_V_RECT; for (int k = 0; k < 4; k++) out->r[k] = (int32_t)Long_val(Field(v, k)); break;
    case 8: out->kind = CCL_V_POINT; out->r[0] = (int32_t)Long_val(Field(v, 0)); out->r[1] = (int32_t)Long_val(Field(v, 1)); break;
    }
}

static value of_ccl(const CclValue *r) {
    CAMLparam0();
    CAMLlocal5(res, tmp, list, cell, str);
    switch (r->kind) {
    case CCL_V_BOOL: res = caml_alloc(1, 0); Store_field(res, 0, Val_bool(r->b)); break;
    case CCL_V_INT: res = caml_alloc(1, 1); Store_field(res, 0, Val_long((intnat)r->i)); break;
    case CCL_V_FLOAT: tmp = caml_copy_double(r->f); res = caml_alloc(1, 2); Store_field(res, 0, tmp); break;
    case CCL_V_STR: tmp = caml_copy_string(r->s ? r->s : ""); res = caml_alloc(1, 3); Store_field(res, 0, tmp); break;
    case CCL_V_COLOR: res = caml_alloc(1, 4); Store_field(res, 0, Val_long((intnat)r->i)); break;
    case CCL_V_REF: res = caml_alloc(1, 5); Store_field(res, 0, Val_long((intnat)r->i)); break;
    case CCL_V_LIST: {
        /* lines joined by '\n' -> string list, built from the end */
        const char *s = r->s ? r->s : "";
        size_t n = strlen(s);
        list = Val_emptylist;
        if (n > 0) {
            size_t end = n;
            for (size_t i = n + 1; i-- > 0;) {
                if (i == 0 || s[i - 1] == '\n') {
                    str = caml_alloc_initialized_string(end - i, s + i);
                    cell = caml_alloc(2, 0);
                    Store_field(cell, 0, str);
                    Store_field(cell, 1, list);
                    list = cell;
                    end = i ? i - 1 : 0;
                }
            }
        }
        res = caml_alloc(1, 6); Store_field(res, 0, list);
        break;
    }
    case CCL_V_RECT: res = caml_alloc(4, 7); for (int k = 0; k < 4; k++) Store_field(res, k, Val_long(r->r[k])); break;
    case CCL_V_POINT: res = caml_alloc(2, 8); Store_field(res, 0, Val_long(r->r[0])); Store_field(res, 1, Val_long(r->r[1])); break;
    default: res = Val_int(0);
    }
    CAMLreturn(res);
}

/* argv: an OCaml array of values */
typedef struct { CclValue *v; char **own; int n; } Argv;

static void argv_make(value arr, Argv *a) {
    a->n = (int)Wosize_val(arr);
    a->v = malloc(sizeof(CclValue) * (a->n ? a->n : 1));
    a->own = malloc(sizeof(char *) * (a->n ? a->n : 1));
    for (int i = 0; i < a->n; i++) to_ccl(Field(arr, i), &a->v[i], &a->own[i]);
}

static void argv_free(Argv *a) {
    for (int i = 0; i < a->n; i++) free(a->own[i]);
    free(a->v);
    free(a->own);
}

/* ---- app ---- */

CAMLprim value ccl_ml_app_new(value flags, value widgetset) {
    const char *w = caml_string_length(widgetset) ? String_val(widgetset) : NULL;
    CclApp *a = ccl_app_new((uint32_t)Long_val(flags), w);
    if (a == NULL) { const char *m = ccl_last_error(); caml_failwith(m ? m : "ccl_app_new failed"); }
    return OfId(a);
}
CAMLprim value ccl_ml_app_free(value app) { CHECK(ccl_app_free(App(app))); return Val_unit; }
/* The Material look (Skia widgetset, runtime built with material): dark or light. */
CAMLprim value ccl_ml_material_dark(value app, value dark) { CHECK(ccl_material_dark(App(app), Bool_val(dark))); return Val_unit; }
CAMLprim value ccl_ml_last_error(value unit) { const char *m = ccl_last_error(); return caml_copy_string(m ? m : ""); }
CAMLprim value ccl_ml_load_warnings(value app) { const char *m = ccl_load_warnings(App(app)); return caml_copy_string(m ? m : ""); }
CAMLprim value ccl_ml_register_class(value app, value name) { CHECK(ccl_register_class(App(app), String_val(name))); return Val_unit; }
CAMLprim value ccl_ml_register_all(value app) { CHECK(ccl_register_all(App(app))); return Val_unit; }
CAMLprim value ccl_ml_load_form(value app, value rfm) {
    CclId out = CCL_NONE;
    CHECK(ccl_load_form(App(app), String_val(rfm), &out));
    return OfId(out);
}
CAMLprim value ccl_ml_find(value app, value owner, value name) { return OfId(ccl_find(App(app), Id(owner), String_val(name))); }
CAMLprim value ccl_ml_main_form(value app) { return OfId(ccl_main_form(App(app))); }
CAMLprim value ccl_ml_form_of(value app, value id) { return OfId(ccl_form_of(App(app), Id(id))); }
CAMLprim value ccl_ml_component_name(value app, value id) { const char *s = ccl_component_name(App(app), Id(id)); return caml_copy_string(s ? s : ""); }
CAMLprim value ccl_ml_component_class(value app, value id) { const char *s = ccl_component_class(App(app), Id(id)); return caml_copy_string(s ? s : ""); }

/* ---- properties ---- */

CAMLprim value ccl_ml_get_str(value app, value id, value path) {
    const char *out = NULL;
    CHECK(ccl_get_str(App(app), Id(id), String_val(path), &out));
    return caml_copy_string(out ? out : "");
}
CAMLprim value ccl_ml_get_int(value app, value id, value path) {
    int64_t out = 0;
    CHECK(ccl_get_int(App(app), Id(id), String_val(path), &out));
    return Val_long((intnat)out);
}
CAMLprim value ccl_ml_get_bool(value app, value id, value path) {
    bool out = false;
    CHECK(ccl_get_bool(App(app), Id(id), String_val(path), &out));
    return Val_bool(out);
}
CAMLprim value ccl_ml_set_str(value app, value id, value path, value v) { CHECK(ccl_set_str(App(app), Id(id), String_val(path), String_val(v))); return Val_unit; }
CAMLprim value ccl_ml_set_int(value app, value id, value path, value v) { CHECK(ccl_set_int(App(app), Id(id), String_val(path), Long_val(v))); return Val_unit; }
CAMLprim value ccl_ml_set_bool(value app, value id, value path, value v) { CHECK(ccl_set_bool(App(app), Id(id), String_val(path), Bool_val(v))); return Val_unit; }
CAMLprim value ccl_ml_prop_kind(value app, value id, value path) {
    int32_t k = ccl_prop_kind(App(app), Id(id), String_val(path));
    CHECK(k);
    return Val_long(k);
}
CAMLprim value ccl_ml_prop_list(value app, value id) {
    const char *out = NULL;
    CHECK(ccl_prop_list(App(app), Id(id), &out));
    return caml_copy_string(out ? out : "");
}
CAMLprim value ccl_ml_method_list(value app, value id) {
    const char *out = NULL;
    CHECK(ccl_method_list(App(app), Id(id), &out));
    return caml_copy_string(out ? out : "");
}

/* ---- methods ---- */

CAMLprim value ccl_ml_call(value app, value id, value meth, value arr) {
    CAMLparam4(app, id, meth, arr);
    CAMLlocal1(res);
    Argv a;
    CclValue out;
    memset(&out, 0, sizeof out);
    argv_make(arr, &a);
    int32_t st = ccl_call(App(app), Id(id), String_val(meth), a.v, a.n, &out);
    argv_free(&a);
    CHECK(st);
    res = of_ccl(&out);
    CAMLreturn(res);
}

CAMLprim value ccl_ml_canvas_call(value args, value meth, value arr) {
    CAMLparam3(args, meth, arr);
    CAMLlocal1(res);
    Argv a;
    CclValue out;
    memset(&out, 0, sizeof out);
    argv_make(arr, &a);
    int32_t st = ccl_canvas_call(Args(args), String_val(meth), a.v, a.n, &out);
    argv_free(&a);
    CHECK(st);
    res = of_ccl(&out);
    CAMLreturn(res);
}

/* ---- events and form methods ---- */

typedef struct { value clos; } Handler;

static void trampoline(CclApp *app, CclId sender, CclArgs *args, void *user) {
    Handler *h = (Handler *)user;
    caml_callback3(h->clos, OfId(app), OfId(sender), OfId(args));
}

static void free_handler(void *user) {
    Handler *h = (Handler *)user;
    caml_remove_generational_global_root(&h->clos);
    free(h);
}

static Handler *handler_new(value clos) {
    Handler *h = malloc(sizeof *h);
    h->clos = clos;
    caml_register_generational_global_root(&h->clos);
    return h;
}

CAMLprim value ccl_ml_bind_event(value app, value id, value event, value clos) {
    Handler *h = handler_new(clos);
    int32_t st = ccl_bind_event(App(app), Id(id), String_val(event), trampoline, h, free_handler);
    if (st < 0) { free_handler(h); ccl_ml_fail(st); }
    return Val_unit;
}

CAMLprim value ccl_ml_register_method(value app, value name, value clos) {
    Handler *h = handler_new(clos);
    int32_t st = ccl_register_method(App(app), String_val(name), trampoline, h, free_handler);
    if (st < 0) { free_handler(h); ccl_ml_fail(st); }
    return Val_unit;
}

/* ---- event arguments ---- */

CAMLprim value ccl_ml_args_kind(value args) { return Val_long(ccl_args_kind(Args(args))); }
CAMLprim value ccl_ml_args_type(value args) { const char *s = ccl_args_type(Args(args)); return caml_copy_string(s ? s : ""); }
CAMLprim value ccl_ml_args_fields(value args) {
    const char *out = NULL;
    CHECK(ccl_args_fields(Args(args), &out));
    return caml_copy_string(out ? out : "");
}
CAMLprim value ccl_ml_args_get(value args, value field) {
    CclValue out;
    memset(&out, 0, sizeof out);
    CHECK(ccl_args_get(Args(args), String_val(field), &out));
    return of_ccl(&out);
}
CAMLprim value ccl_ml_args_set(value args, value field, value v) {
    CclValue in;
    char *own;
    to_ccl(v, &in, &own);
    int32_t st = ccl_args_set(Args(args), String_val(field), &in);
    free(own);
    CHECK(st);
    return Val_unit;
}

/* ---- running ---- */

CAMLprim value ccl_ml_show_form(value app, value id) { CHECK(ccl_show_form(App(app), Id(id))); return Val_unit; }
CAMLprim value ccl_ml_hide_form(value app, value id) { CHECK(ccl_hide_form(App(app), Id(id))); return Val_unit; }
CAMLprim value ccl_ml_show_modal(value app, value id) {
    int32_t r = ccl_show_modal(App(app), Id(id));
    CHECK(r);
    return Val_long(r);
}
CAMLprim value ccl_ml_run(value app) { CHECK(ccl_run(App(app))); return Val_unit; }
CAMLprim value ccl_ml_terminate(value app) { CHECK(ccl_terminate(App(app))); return Val_unit; }
CAMLprim value ccl_ml_process_messages(value app) { CHECK(ccl_process_messages(App(app))); return Val_unit; }
CAMLprim value ccl_ml_sync(value app) { CHECK(ccl_sync(App(app))); return Val_unit; }
CAMLprim value ccl_ml_pump(value app, value n) { CHECK(ccl_pump(App(app), (uint32_t)Long_val(n))); return Val_unit; }
CAMLprim value ccl_ml_click(value app, value id) { CHECK(ccl_click(App(app), Id(id))); return Val_unit; }
CAMLprim value ccl_ml_show_message(value app, value msg) { CHECK(ccl_show_message(App(app), String_val(msg))); return Val_unit; }
CAMLprim value ccl_ml_message_dlg(value app, value caption, value msg, value type, value buttons) {
    int32_t r = ccl_message_dlg(App(app), String_val(caption), String_val(msg), (int32_t)Long_val(type), (uint32_t)Long_val(buttons));
    CHECK(r);
    return Val_long(r);
}
