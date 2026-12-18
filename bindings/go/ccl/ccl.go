// Package ccl is CCL (the component library of Final Forge) for Go, over
// CCL's C ABI (bindings/capi, ccl-capi) with cgo: forms designed in Final
// Forge (.rfm files) are loaded and driven from Go.
//
// Building needs cgo (CGO_ENABLED=1 and a C compiler) and the CCL C
// library; Final Forge sets the environment of its Go builds:
//
//	CGO_CFLAGS=-I<ccl>/bindings/capi/include
//	CGO_LDFLAGS=<libccl.a> <the system libraries rustc names>       (Linux, macOS)
//	CGO_LDFLAGS=-L<folder of ccl.dll>                               (Windows)
//
// On Windows cgo uses MinGW's gcc (or zig cc), which cannot read the MSVC
// static library Rust builds; it links the DLL instead (ccl.dll, kept
// alone in the folder -L names), and ccl.dll must sit beside the
// program.  The library is named here, once, by the cgo line below: naming
// it in CGO_LDFLAGS too would put it on the link line once for every cgo
// package (runtime/cgo and this one).
//
// Calls must be made on the thread that made the App.  This package locks
// the main goroutine to the main thread in init, so an App made in main
// (or in a package-level variable initializer of main) is on it; handlers
// run on that thread inside App.Run.  Other goroutines use Sender.Queue,
// Progress and RunInBackground.
//
// Errors: the low-level calls (App, Component.GetStr/SetStr..., Call)
// return an *Error.  The typed wrappers of classes.go (Button.Caption,
// Button.SetCaption, ListBox.Add...) keep handler code short and panic
// with an *Error when CCL refuses (like regexp.MustCompile); a panic in a
// handler is recovered by the event trampoline and reported on stderr.
package ccl

/*
#cgo CFLAGS: -I${SRCDIR}/../../capi/include
#cgo windows LDFLAGS: -lccl
#include <stdlib.h>
#include <stdint.h>
#include "ccl.h"

// callbacks.c
int32_t cclgo_register_method(CclApp *app, const char *method, uintptr_t h);
int32_t cclgo_bind_event(CclApp *app, CclId id, const char *event, uintptr_t h);
int32_t cclgo_sender_queue(const CclSender *s, uintptr_t h);
CclProgress *cclgo_progress_new(CclApp *app, uintptr_t h);
int32_t cclgo_run_background(CclApp *app, uintptr_t h);
*/
import "C"

import (
	"fmt"
	"os"
	"runtime"
	"runtime/cgo"
	"runtime/debug"
	"strings"
	"unsafe"
)

func init() {
	// CCL (and GTK under it) wants every call on one thread: the main one.
	runtime.LockOSThread()
}

// ---- errors -----------------------------------------------------------------------

// Error codes (CCL_E_*).
const (
	ErrArg         = -1
	ErrNoComponent = -2
	ErrNoProperty  = -3
	ErrType        = -4
	ErrInvalid     = -5
	ErrLoad        = -6
	ErrThread      = -7
	ErrPanic       = -8
	ErrUnsupported = -9
	ErrNoClass     = -10
	ErrState       = -11
)

// Error is a failed CCL call: its code (Err*) and CCL's message.
type Error struct {
	Code int
	Msg  string
	Call string
}

func (e *Error) Error() string {
	if e.Call != "" {
		return fmt.Sprintf("ccl: %s: %s (code %d)", e.Call, e.Msg, e.Code)
	}
	return fmt.Sprintf("ccl: %s (code %d)", e.Msg, e.Code)
}

// lastError is CCL's message of the last failed call on this thread.
func lastError() string {
	return C.GoString(C.ccl_last_error())
}

func check(code C.int32_t, call string) error {
	if code >= 0 {
		return nil
	}
	return &Error{Code: int(code), Msg: lastError(), Call: call}
}

// must panics with err when it is one.
func must(err error) {
	if err != nil {
		panic(err)
	}
}

// ---- values -------------------------------------------------------------------------

// Rect is CCL's rectangle (left, top, right, bottom).
type Rect struct{ Left, Top, Right, Bottom int32 }

// Point is CCL's point.
type Point struct{ X, Y int32 }

// Value kinds (CCL_V_*).
const (
	KindNil = iota
	KindBool
	KindInt
	KindFloat
	KindStr
	KindColor
	KindRef
	KindList
	KindRect
	KindPoint
)

// Value is a method argument: build one with Bool, Int, Float, Str, Color,
// Ref, List, RectV or PointV.
type Value struct {
	Kind int
	B    bool
	I    int64
	F    float64
	S    string
	R    [4]int32
}

func Bool(b bool) Value         { return Value{Kind: KindBool, B: b} }
func Int(i int) Value           { return Value{Kind: KindInt, I: int64(i)} }
func Float(f float64) Value     { return Value{Kind: KindFloat, F: f} }
func Str(s string) Value        { return Value{Kind: KindStr, S: s} }
func Color(rgb uint32) Value    { return Value{Kind: KindColor, I: int64(rgb)} }
func Ref(c Component) Value     { return Value{Kind: KindRef, I: int64(c.id)} }
func List(lines []string) Value { return Value{Kind: KindList, S: strings.Join(lines, "\n")} }
func RectV(r Rect) Value        { return Value{Kind: KindRect, R: [4]int32{r.Left, r.Top, r.Right, r.Bottom}} }
func PointV(p Point) Value      { return Value{Kind: KindPoint, R: [4]int32{p.X, p.Y, 0, 0}} }

// Result is a method's result (strings are copies).
type Result struct{ v Value }

func (r Result) AsBool() bool {
	return r.v.B || (r.v.Kind == KindInt && r.v.I != 0)
}
func (r Result) AsInt() int {
	if r.v.Kind == KindFloat {
		return int(r.v.F)
	}
	return int(r.v.I)
}
func (r Result) AsFloat() float64 {
	if r.v.Kind == KindFloat {
		return r.v.F
	}
	return float64(r.v.I)
}
func (r Result) AsStr() string { return r.v.S }
func (r Result) AsList() []string {
	if r.v.S == "" {
		return nil
	}
	return strings.Split(r.v.S, "\n")
}
func (r Result) AsColor() uint32 { return uint32(r.v.I & 0xFFFFFF) }
func (r Result) AsRect() Rect    { return Rect{r.v.R[0], r.v.R[1], r.v.R[2], r.v.R[3]} }
func (r Result) AsPoint() Point  { return Point{r.v.R[0], r.v.R[1]} }

// AsComponent is a Ref result: a component of app.
func (r Result) AsComponent(app *App) Component {
	return Component{app: app, id: uint64(r.v.I)}
}

// toC converts values for a call; the strings are C copies that free releases.
func toC(args []Value) (vals []C.CclValue, free func()) {
	vals = make([]C.CclValue, len(args))
	var keep []*C.char
	for i, a := range args {
		v := &vals[i]
		v.kind = C.int32_t(a.Kind)
		switch a.Kind {
		case KindBool:
			if a.B {
				v.b = 1
			}
		case KindInt, KindColor, KindRef:
			v.i = C.int64_t(a.I)
		case KindFloat:
			v.f = C.double(a.F)
		case KindStr, KindList:
			s := C.CString(a.S)
			keep = append(keep, s)
			v.s = s
		case KindRect, KindPoint:
			for k := 0; k < 4; k++ {
				v.r[k] = C.int32_t(a.R[k])
			}
		}
	}
	return vals, func() {
		for _, s := range keep {
			C.free(unsafe.Pointer(s))
		}
	}
}

// fromC copies a value CCL returned (its strings are only valid until the
// next call).
func fromC(v *C.CclValue) Value {
	out := Value{Kind: int(v.kind), B: v.b != 0, I: int64(v.i), F: float64(v.f)}
	if v.s != nil {
		out.S = C.GoString(v.s)
	}
	for k := 0; k < 4; k++ {
		out.R[k] = int32(v.r[k])
	}
	return out
}

// ---- the app ------------------------------------------------------------------------

// Options of NewApp.
type Options struct {
	// WidgetSet is "" for the platform's (Win32; GTK elsewhere), or "gtk",
	// "text", "nogui" (headless: tests, selftests), "skia" (a runtime built
	// with Skia) or "skia-headless" (Skia in memory, driven by CCL_SKIA_SCRIPT).
	WidgetSet string
}

// App is a CCL application: its classes, forms and message loop.
type App struct {
	raw *C.CclApp

	loading int      // > 0 while LoadFormThen loads a form
	queued  []func() // argument-less events fired meanwhile, run when it is ready
}

// NewApp makes an app.  It is lean: register the classes the forms use
// (RegisterButton..., or the RegisterFormN a unit generates) so only they
// are linked, or call RegisterAll.
func NewApp(opts Options) (*App, error) {
	var ws *C.char
	if opts.WidgetSet != "" {
		ws = C.CString(opts.WidgetSet)
		defer C.free(unsafe.Pointer(ws))
	}
	raw := C.ccl_app_new(0, ws)
	if raw == nil {
		return nil, &Error{Code: ErrPanic, Msg: "ccl_app_new failed: " + lastError()}
	}
	return &App{raw: raw}, nil
}

// Close frees the app (not inside a handler).
func (a *App) Close() error {
	if a.raw == nil {
		return nil
	}
	err := check(C.ccl_app_free(a.raw), "ccl_app_free")
	a.raw = nil
	return err
}

// RegisterAll registers every class (links them all in).
func (a *App) RegisterAll() error { return check(C.ccl_register_all(a.raw), "ccl_register_all") }

// RegisterClass registers one class by name (links every class in; the
// typed RegisterXxx register one).  For classes of component packages.
func (a *App) RegisterClass(name string) error {
	s := C.CString(name)
	defer C.free(unsafe.Pointer(s))
	return check(C.ccl_register_class(a.raw, s), "ccl_register_class")
}

// LoadForm loads a form from the text of a .rfm and returns it.  The
// methods it names (OnClick = Button1Click) must be registered before
// (RegisterMethod, BindHandlers).
func (a *App) LoadForm(rfm string) (Component, error) {
	s := C.CString(rfm)
	defer C.free(unsafe.Pointer(s))
	var id C.CclId
	if err := check(C.ccl_load_form(a.raw, s, &id), "ccl_load_form"); err != nil {
		return Component{}, err
	}
	if w := C.GoString(C.ccl_load_warnings(a.raw)); w != "" {
		fmt.Fprintln(os.Stderr, "ccl:", w)
	}
	return Component{app: a, id: uint64(id)}, nil
}

// LoadFormThen is LoadForm for forms whose handlers use a struct the caller
// fills from the loaded form (the generated Form1 with its Button1... fields).
// CCL fires OnCreate while the form loads, before LoadForm has returned: such
// a handler would see the struct empty (zero Components).  LoadFormThen holds
// back the events without arguments fired during the load, calls ready with
// the loaded form (fill the struct there), then runs them in order.
func (a *App) LoadFormThen(rfm string, ready func(root Component)) (Component, error) {
	a.loading++
	root, err := a.LoadForm(rfm)
	a.loading--
	queued := a.queued
	a.queued = nil
	if err != nil {
		return root, err
	}
	if ready != nil {
		ready(root)
	}
	for _, run := range queued {
		run()
	}
	return root, nil
}

// LoadFormChain loads an inherited form: the first ancestor's .rfm text
// first, the form's own last.
func (a *App) LoadFormChain(rfms []string) (Component, error) {
	ptrs := make([]*C.char, len(rfms))
	for i, t := range rfms {
		ptrs[i] = C.CString(t)
	}
	defer func() {
		for _, p := range ptrs {
			C.free(unsafe.Pointer(p))
		}
	}()
	var id C.CclId
	if len(ptrs) == 0 {
		return Component{}, &Error{Code: ErrArg, Msg: "no form texts"}
	}
	if err := check(C.ccl_load_form_chain(a.raw, (**C.char)(unsafe.Pointer(&ptrs[0])), C.int32_t(len(ptrs)), &id), "ccl_load_form_chain"); err != nil {
		return Component{}, err
	}
	return Component{app: a, id: uint64(id)}, nil
}

// RegisterFrame registers a frame (a user component designed in Final
// Forge) as class name, so forms can hold it; before the forms load.
func (a *App) RegisterFrame(name, rfm string) error {
	n, r := C.CString(name), C.CString(rfm)
	defer C.free(unsafe.Pointer(n))
	defer C.free(unsafe.Pointer(r))
	return check(C.ccl_register_frame(a.raw, n, r), "ccl_register_frame")
}

// MainForm is the first form loaded.
func (a *App) MainForm() Component {
	return Component{app: a, id: uint64(C.ccl_main_form(a.raw))}
}

// Run shows the main form and runs the message loop until the form closes
// or Terminate.
func (a *App) Run() error { return check(C.ccl_run(a.raw), "ccl_run") }

// Terminate ends Run.
func (a *App) Terminate() error { return check(C.ccl_terminate(a.raw), "ccl_terminate") }

// ProcessMessages handles the pending messages and returns.
func (a *App) ProcessMessages() error {
	return check(C.ccl_process_messages(a.raw), "ccl_process_messages")
}

// Pump processes messages n times (tests).
func (a *App) Pump(n int) error { return check(C.ccl_pump(a.raw, C.uint32_t(n)), "ccl_pump") }

// ShowMessage shows a message box.
func (a *App) ShowMessage(msg string) error {
	s := C.CString(msg)
	defer C.free(unsafe.Pointer(s))
	return check(C.ccl_show_message(a.raw, s), "ccl_show_message")
}

// MaterialDark switches the Material look between light and dark (a runtime
// built for Skia).
func (a *App) MaterialDark(dark bool) error {
	var d C.int32_t
	if dark {
		d = 1
	}
	return check(C.ccl_material_dark(a.raw, d), "ccl_material_dark")
}

// Message dialog types and buttons (MessageDlg).
const (
	MtWarning = iota
	MtError
	MtInformation
	MtConfirmation
	MtCustom
)
const (
	BtnYes = 1 << iota
	BtnNo
	BtnOK
	BtnCancel
	BtnAbort
	BtnRetry
	BtnIgnore
	BtnAll
	BtnNoToAll
	BtnYesToAll
	BtnClose
)

// MessageDlg shows a dialog and returns the button (Mr*) pressed.
func (a *App) MessageDlg(caption, msg string, dlgType int, buttons uint32) (int, error) {
	c, m := C.CString(caption), C.CString(msg)
	defer C.free(unsafe.Pointer(c))
	defer C.free(unsafe.Pointer(m))
	r := C.ccl_message_dlg(a.raw, c, m, C.int32_t(dlgType), C.uint32_t(buttons))
	if err := check(r, "ccl_message_dlg"); err != nil {
		return 0, err
	}
	return int(r), nil
}

// RegisterMethod registers a method a .rfm names (OnClick = Button1Click),
// before the form loads.
func (a *App) RegisterMethod(name string, h func(Event)) error {
	s := C.CString(name)
	defer C.free(unsafe.Pointer(s))
	hd := cgo.NewHandle(&eventHandler{app: a, fn: h, name: name})
	if err := check(C.cclgo_register_method(a.raw, s, C.uintptr_t(hd)), "ccl_register_method"); err != nil {
		hd.Delete()
		return err
	}
	return nil
}

// ---- components -----------------------------------------------------------------------

// None is the id of no component.
const None = ^uint64(0)

// Component is a component of an app: a form, a button... by id.  The typed
// classes (Button, Edit...) embed it.
//
// The zero Component (and the result of a Find that found nothing) is no
// component: every call on it fails with an *Error (code ErrNoComponent,
// "ccl: component not found (Button1)") - or panics with that *Error in the
// Must/typed wrappers - instead of crashing.  IsNone tells them apart.
// Beware: the form struct Final Forge generates (Form1 with its Button1,
// Label1... fields) is filled only after the form is loaded; handlers run
// while loading (OnCreate) see it filled because CreateForm1 defers them
// (see LoadFormThen), but code of your own run earlier sees zero Components.
type Component struct {
	app  *App
	id   uint64
	name string // what a failed Find looked for, for messages
}

// IsNone reports whether c is no component (the zero Component, a Find that
// found nothing, or a component of a closed app).
func (c Component) IsNone() bool {
	return c.app == nil || c.app.raw == nil || c.id == None
}

// ID is the component's id in its app.
func (c Component) ID() uint64 { return c.id }

// App is the component's app.
func (c Component) App() *App { return c.app }

// notFound is the error of calls on c when it is no component.
func (c Component) notFound(call string) error {
	what := c.name
	if what == "" {
		switch {
		case c.app == nil:
			what = "zero ccl.Component: not set yet, e.g. a form field used before the form was loaded"
		case c.app.raw == nil:
			what = "the app is closed"
		default:
			what = "no such component"
		}
	}
	return &Error{Code: ErrNoComponent, Msg: "component not found (" + what + ")", Call: call}
}

// rawApp is the C app of c, or the error saying c is no component.
func (c Component) rawApp(call string) (*C.CclApp, error) {
	if c.IsNone() {
		return nil, c.notFound(call)
	}
	return c.app.raw, nil
}

// mustApp is rawApp that panics with the error.
func (c Component) mustApp(call string) *C.CclApp {
	raw, err := c.rawApp(call)
	must(err)
	return raw
}

// Find is the component named name that c owns (c.Find("Button1")).  When
// there is none the result is none: IsNone is true, and calls on it fail
// with "component not found (name)".
func (c Component) Find(name string) Component {
	raw, err := c.rawApp("find " + name)
	if err != nil {
		return Component{app: c.app, id: None, name: name}
	}
	s := C.CString(name)
	defer C.free(unsafe.Pointer(s))
	return Component{app: c.app, id: uint64(C.ccl_find(raw, C.CclId(c.id), s)), name: name}
}

// Lookup is Find with an ok result: ok is false when c has no component named name.
func (c Component) Lookup(name string) (Component, bool) {
	f := c.Find(name)
	return f, !f.IsNone()
}

// Form is the form the component belongs to (a form is its own).
func (c Component) Form() Component {
	raw, err := c.rawApp("form")
	if err != nil {
		return Component{app: c.app, id: None, name: c.name}
	}
	return Component{app: c.app, id: uint64(C.ccl_form_of(raw, C.CclId(c.id)))}
}

// Name is the component's name ("Button1"); "" for none.
func (c Component) Name() string {
	if c.IsNone() {
		return c.name
	}
	return C.GoString(C.ccl_component_name(c.app.raw, C.CclId(c.id)))
}

// Class is the component's class name ("Button"); "" for none.
func (c Component) Class() string {
	if c.IsNone() {
		return ""
	}
	return C.GoString(C.ccl_component_class(c.app.raw, C.CclId(c.id)))
}

// GetStr is any property by path ("Caption", "Font.Size"), as text.
func (c Component) GetStr(path string) (string, error) {
	if _, err := c.rawApp("get " + path); err != nil {
		return "", err
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	var out *C.char
	if err := check(C.ccl_get_str(c.app.raw, C.CclId(c.id), p, &out), "get "+path); err != nil {
		return "", err
	}
	return C.GoString(out), nil
}

// SetStr sets a property from text.
func (c Component) SetStr(path, v string) error {
	if _, err := c.rawApp("set " + path); err != nil {
		return err
	}
	p, s := C.CString(path), C.CString(v)
	defer C.free(unsafe.Pointer(p))
	defer C.free(unsafe.Pointer(s))
	return check(C.ccl_set_str(c.app.raw, C.CclId(c.id), p, s), "set "+path)
}

func (c Component) GetInt(path string) (int, error) {
	if _, err := c.rawApp("get " + path); err != nil {
		return 0, err
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	var out C.int64_t
	if err := check(C.ccl_get_int(c.app.raw, C.CclId(c.id), p, &out), "get "+path); err != nil {
		return 0, err
	}
	return int(out), nil
}

func (c Component) SetInt(path string, v int) error {
	if _, err := c.rawApp("set " + path); err != nil {
		return err
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	return check(C.ccl_set_int(c.app.raw, C.CclId(c.id), p, C.int64_t(v)), "set "+path)
}

func (c Component) GetBool(path string) (bool, error) {
	if _, err := c.rawApp("get " + path); err != nil {
		return false, err
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	var out C.bool
	if err := check(C.ccl_get_bool(c.app.raw, C.CclId(c.id), p, &out), "get "+path); err != nil {
		return false, err
	}
	return bool(out), nil
}

func (c Component) SetBool(path string, v bool) error {
	if _, err := c.rawApp("set " + path); err != nil {
		return err
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	return check(C.ccl_set_bool(c.app.raw, C.CclId(c.id), p, C.bool(v)), "set "+path)
}

// GetFloat reads a float property (through its text).
func (c Component) GetFloat(path string) (float64, error) {
	s, err := c.GetStr(path)
	if err != nil {
		return 0, err
	}
	var f float64
	if _, err := fmt.Sscanf(strings.TrimSpace(s), "%g", &f); err != nil {
		return 0, &Error{Code: ErrType, Msg: fmt.Sprintf("%s is %q, not a number", path, s)}
	}
	return f, nil
}

// SetFloat sets a float property.
func (c Component) SetFloat(path string, v float64) error {
	return c.SetStr(path, fmt.Sprintf("%g", v))
}

// PropKind is the kind of a property (Kind* of CCL_KIND_*): -1 when unknown.
func (c Component) PropKind(path string) int {
	if c.IsNone() {
		return -1
	}
	p := C.CString(path)
	defer C.free(unsafe.Pointer(p))
	return int(C.ccl_prop_kind(c.app.raw, C.CclId(c.id), p))
}

// PropList is the component's properties, one per line.
func (c Component) PropList() (string, error) {
	if _, err := c.rawApp("ccl_prop_list"); err != nil {
		return "", err
	}
	var out *C.char
	if err := check(C.ccl_prop_list(c.app.raw, C.CclId(c.id), &out), "ccl_prop_list"); err != nil {
		return "", err
	}
	return C.GoString(out), nil
}

// MethodList is "Name(p: Kind): Kind" lines, one per method.
func (c Component) MethodList() (string, error) {
	if _, err := c.rawApp("ccl_method_list"); err != nil {
		return "", err
	}
	var out *C.char
	if err := check(C.ccl_method_list(c.app.raw, C.CclId(c.id), &out), "ccl_method_list"); err != nil {
		return "", err
	}
	return C.GoString(out), nil
}

// Call calls a method by name ("Add", "AddNode") with values.
func (c Component) Call(method string, args ...Value) (Result, error) {
	if _, err := c.rawApp("call " + method); err != nil {
		return Result{}, err
	}
	m := C.CString(method)
	defer C.free(unsafe.Pointer(m))
	vals, free := toC(args)
	defer free()
	var out C.CclValue
	var argv *C.CclValue
	if len(vals) > 0 {
		argv = &vals[0]
	}
	if err := check(C.ccl_call(c.app.raw, C.CclId(c.id), m, argv, C.int32_t(len(vals)), &out), "call "+method); err != nil {
		return Result{}, err
	}
	return Result{v: fromC(&out)}, nil
}

// MustCall is Call that panics on an error (what the typed wrappers use).
func (c Component) MustCall(method string, args ...Value) Result {
	r, err := c.Call(method, args...)
	must(err)
	return r
}

// Click clicks a control as the user would.
func (c Component) Click() error {
	raw, err := c.rawApp("click")
	if err != nil {
		return err
	}
	return check(C.ccl_click(raw, C.CclId(c.id)), "click")
}

// ShowForm shows the form (a form component).
func (c Component) ShowForm() error {
	if _, err := c.rawApp("ccl_show_form"); err != nil {
		return err
	}
	return check(C.ccl_show_form(c.app.raw, C.CclId(c.id)), "ccl_show_form")
}

// HideForm hides the form.
func (c Component) HideForm() error {
	if _, err := c.rawApp("ccl_hide_form"); err != nil {
		return err
	}
	return check(C.ccl_hide_form(c.app.raw, C.CclId(c.id)), "ccl_hide_form")
}

// ShowModalForm shows the form modally and returns its modal result (Mr*).
func (c Component) ShowModalForm() (int, error) {
	if _, err := c.rawApp("ccl_show_modal"); err != nil {
		return 0, err
	}
	r := C.ccl_show_modal(c.app.raw, C.CclId(c.id))
	if err := check(r, "ccl_show_modal"); err != nil {
		return 0, err
	}
	return int(r), nil
}

// Pixel is pixel (x, y) of the control painted offscreen, 0xRRGGBB (tests).
func (c Component) Pixel(x, y int) (uint32, error) {
	if _, err := c.rawApp("ccl_control_pixel"); err != nil {
		return 0, err
	}
	var out C.uint32_t
	if err := check(C.ccl_control_pixel(c.app.raw, C.CclId(c.id), C.int32_t(x), C.int32_t(y), &out), "ccl_control_pixel"); err != nil {
		return 0, err
	}
	return uint32(out), nil
}

// Bind binds a handler to an event of the component ("OnClick").  The
// handler runs on the UI thread with the event; it lives as long as the app.
func (c Component) Bind(event string, h func(Event)) error {
	if _, err := c.rawApp("bind " + event); err != nil {
		return err
	}
	e := C.CString(event)
	defer C.free(unsafe.Pointer(e))
	hd := cgo.NewHandle(&eventHandler{app: c.app, fn: h, name: event})
	if err := check(C.cclgo_bind_event(c.app.raw, C.CclId(c.id), e, C.uintptr_t(hd)), "bind "+event); err != nil {
		hd.Delete()
		return err
	}
	return nil
}

// ---- events ---------------------------------------------------------------------------

type eventHandler struct {
	app  *App
	fn   func(Event)
	name string // the method or event it is bound to, for messages
}

// reportPanic prints a recovered panic of a handler on stderr: what ran,
// the panic, and the Go stack of the panic.  The app keeps running.
func reportPanic(kind, what string, r any) {
	fmt.Fprintf(os.Stderr, "ccl: %s panicked: %v\n", kind, r)
	if what != "" {
		fmt.Fprintf(os.Stderr, "ccl:   in %s\n", what)
	}
	fmt.Fprintf(os.Stderr, "%s\n", debug.Stack())
}

// describe is "OnClick of Button1 (Button)" for a message.
func (h *eventHandler) describe(sender Component) string {
	what := h.name
	if what == "" {
		what = "handler"
	}
	if n := sender.Name(); n != "" {
		what += " of " + n
		if c := sender.Class(); c != "" {
			what += " (" + c + ")"
		}
	}
	return what
}

// run calls the handler, reporting a panic.
func (h *eventHandler) run(ev Event) {
	defer func() {
		if r := recover(); r != nil {
			reportPanic("handler", h.describe(ev.Sender), r)
		}
	}()
	h.fn(ev)
}

// Args kinds (CCL_ARGS_*).
const (
	ArgsNone = iota
	ArgsMouse
	ArgsMouseMove
	ArgsMouseWheel
	ArgsKey
	ArgsKeyPress
	ArgsCloseQuery
	ArgsClose
	ArgsString
	ArgsOther
)

// Event is a running event: its sender and its arguments.  It is valid
// only inside the handler.
type Event struct {
	Sender Component
	args   *C.CclArgs
}

//export cclgoEvent
func cclgoEvent(app *C.CclApp, sender C.CclId, args *C.CclArgs, user C.uintptr_t) {
	h := cgo.Handle(user).Value().(*eventHandler)
	ev := Event{Sender: Component{app: h.app, id: uint64(sender)}, args: args}
	if h.app != nil && h.app.loading > 0 && C.ccl_args_kind(args) == C.int32_t(ArgsNone) {
		// Fired while a form loads (OnCreate): the caller's form struct is
		// not filled yet.  Run it when LoadFormThen's ready func returned.
		ev.args = nil
		h.app.queued = append(h.app.queued, func() { h.run(ev) })
		return
	}
	h.run(ev)
}

//export cclgoFree
func cclgoFree(user C.uintptr_t) {
	cgo.Handle(user).Delete()
}

// Form is the form the event happened in.
func (e Event) Form() Component { return e.Sender.Form() }

// Kind is the arguments' kind (Args*).
func (e Event) Kind() int {
	if e.args == nil {
		return ArgsNone
	}
	return int(C.ccl_args_kind(e.args))
}

// noArgs is the error of argument calls on an Event without arguments: the
// zero Event, or one kept from before its handler returned (arguments are
// valid only inside the handler).
func (e Event) noArgs(call string) error {
	return &Error{Code: ErrState, Msg: "event has no arguments (the zero Event, or used after its handler returned)", Call: call}
}

// ArgsType names the arguments' type ("KeyArgs", "TreeNodeArgs", "()").
func (e Event) ArgsType() string {
	if e.args == nil {
		return ""
	}
	if t := C.ccl_args_type(e.args); t != nil {
		return C.GoString(t)
	}
	return ""
}

// Get is any argument field.
func (e Event) Get(field string) (Result, error) {
	if e.args == nil {
		return Result{}, e.noArgs("args " + field)
	}
	f := C.CString(field)
	defer C.free(unsafe.Pointer(f))
	var out C.CclValue
	if err := check(C.ccl_args_get(e.args, f, &out), "args "+field); err != nil {
		return Result{}, err
	}
	return Result{v: fromC(&out)}, nil
}

// MustGet is Get that panics on an error.
func (e Event) MustGet(field string) Result {
	r, err := e.Get(field)
	must(err)
	return r
}

// Set sets an argument field.
func (e Event) Set(field string, v Value) error {
	if e.args == nil {
		return e.noArgs("set args " + field)
	}
	f := C.CString(field)
	defer C.free(unsafe.Pointer(f))
	vals, free := toC([]Value{v})
	defer free()
	return check(C.ccl_args_set(e.args, f, &vals[0]), "set args "+field)
}

// MustSet is Set that panics on an error.
func (e Event) MustSet(field string, v Value) { must(e.Set(field, v)) }

// ---- the canvas of paint-time events -------------------------------------------------------

// CanvasOf is the canvas of a paint-time event (OnPaint, OnDrawItem...); the
// typed Canvas of classes.go wraps it.
func (e Event) canvasCall(method string, args ...Value) Result {
	if e.args == nil {
		must(e.noArgs("canvas " + method))
	}
	m := C.CString(method)
	defer C.free(unsafe.Pointer(m))
	vals, free := toC(args)
	defer free()
	var out C.CclValue
	var argv *C.CclValue
	if len(vals) > 0 {
		argv = &vals[0]
	}
	must(check(C.ccl_canvas_call(e.args, m, argv, C.int32_t(len(vals)), &out), "canvas "+method))
	return Result{v: fromC(&out)}
}

// ---- other threads ----------------------------------------------------------------------------

// Sender runs jobs on the UI thread for other goroutines.
type Sender struct{ raw *C.CclSender }

// NewSender makes a Sender (on the UI thread).
func (a *App) NewSender() (*Sender, error) {
	s := C.ccl_sender_new(a.raw)
	if s == nil {
		return nil, &Error{Code: ErrState, Msg: "ccl_sender_new failed: " + lastError()}
	}
	return &Sender{raw: s}, nil
}

// Close frees the sender.
func (s *Sender) Close() { C.ccl_sender_free(s.raw) }

type job struct {
	app *App
	fn  func()
}

// Queue runs fn on the UI thread soon (any goroutine).
func (s *Sender) Queue(fn func()) error {
	hd := cgo.NewHandle(&job{fn: fn})
	if err := check(C.cclgo_sender_queue(s.raw, C.uintptr_t(hd)), "ccl_sender_queue"); err != nil {
		hd.Delete()
		return err
	}
	return nil
}

//export cclgoJob
func cclgoJob(app *C.CclApp, user C.uintptr_t) {
	hd := cgo.Handle(user)
	j := hd.Value().(*job)
	hd.Delete()
	defer func() {
		if r := recover(); r != nil {
			reportPanic("job", "Sender.Queue's func", r)
		}
	}()
	j.fn()
}

// Progress is a progress reporter: any goroutine calls Report; the handler
// runs on the UI thread with the latest report (at most once per message cycle).
type Progress struct{ raw *C.CclProgress }

type progressHandler struct{ fn func(value int, text string) }

// NewProgress makes a reporter.
func (a *App) NewProgress(h func(value int, text string)) (*Progress, error) {
	hd := cgo.NewHandle(&progressHandler{fn: h})
	p := C.cclgo_progress_new(a.raw, C.uintptr_t(hd))
	if p == nil {
		hd.Delete()
		return nil, &Error{Code: ErrState, Msg: "ccl_progress_new failed: " + lastError()}
	}
	return &Progress{raw: p}, nil
}

// Report reports progress (any goroutine).
func (p *Progress) Report(value int, text string) {
	s := C.CString(text)
	defer C.free(unsafe.Pointer(s))
	C.ccl_progress_report(p.raw, C.int64_t(value), s)
}

// Close frees the reporter.
func (p *Progress) Close() { C.ccl_progress_free(p.raw) }

//export cclgoProgress
func cclgoProgress(app *C.CclApp, value C.int64_t, text *C.char, user C.uintptr_t) {
	h := cgo.Handle(user).Value().(*progressHandler)
	defer func() {
		if r := recover(); r != nil {
			reportPanic("progress handler", fmt.Sprintf("progress report %d %q", int(value), C.GoString(text)), r)
		}
	}()
	h.fn(int(value), C.GoString(text))
}

type background struct {
	work func()
	done func()
}

// RunInBackground runs work on a thread of its own, then done on the UI
// thread; the handler returns at once and the form stays responsive.  work
// must not touch components (report through a Progress).
func (a *App) RunInBackground(work, done func()) error {
	hd := cgo.NewHandle(&background{work: work, done: done})
	if err := check(C.cclgo_run_background(a.raw, C.uintptr_t(hd)), "ccl_run_background"); err != nil {
		hd.Delete()
		return err
	}
	return nil
}

//export cclgoWork
func cclgoWork(user C.uintptr_t) {
	b := cgo.Handle(user).Value().(*background)
	defer func() {
		if r := recover(); r != nil {
			reportPanic("background work", "RunInBackground's work func", r)
		}
	}()
	b.work()
}

//export cclgoDone
func cclgoDone(app *C.CclApp, user C.uintptr_t) {
	hd := cgo.Handle(user)
	b := hd.Value().(*background)
	hd.Delete()
	defer func() {
		if r := recover(); r != nil {
			reportPanic("done handler", "RunInBackground's done func", r)
		}
	}()
	if b.done != nil {
		b.done()
	}
}

// Taskbar progress states.
const (
	TaskbarNone = iota
	TaskbarIndeterminate
	TaskbarNormal
	TaskbarError
	TaskbarPaused
)

// SetTaskbarProgress shows progress on the form's task bar button (Windows).
func (c Component) SetTaskbarProgress(state int, completed, total uint64) error {
	if _, err := c.rawApp("ccl_set_taskbar_progress"); err != nil {
		return err
	}
	return check(C.ccl_set_taskbar_progress(c.app.raw, C.CclId(c.id), C.int32_t(state), C.uint64_t(completed), C.uint64_t(total)), "ccl_set_taskbar_progress")
}
