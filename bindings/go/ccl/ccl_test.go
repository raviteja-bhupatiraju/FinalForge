package ccl

import (
	"errors"
	"strings"
	"testing"
)

// The zero Component, a Find that found nothing and an Event without
// arguments fail with descriptive errors; none of this needs an app.
func TestZeroValuesAreSafe(t *testing.T) {
	var c Component
	if !c.IsNone() {
		t.Fatal("the zero Component is none")
	}
	calls := map[string]func() error{
		"GetStr":  func() error { _, err := c.GetStr("Caption"); return err },
		"SetStr":  func() error { return c.SetStr("Caption", "x") },
		"GetInt":  func() error { _, err := c.GetInt("Left"); return err },
		"SetBool": func() error { return c.SetBool("Visible", true) },
		"Call":    func() error { _, err := c.Call("Add", Str("x")); return err },
		"Click":   func() error { return c.Click() },
		"Bind":    func() error { return c.Bind("OnClick", func(Event) {}) },
	}
	for name, call := range calls {
		err := call()
		var e *Error
		if !errors.As(err, &e) || e.Code != ErrNoComponent || !strings.Contains(e.Error(), "component not found") {
			t.Errorf("%s on the zero Component: %v", name, err)
		}
	}
	if c.Name() != "" || c.Class() != "" || c.PropKind("Caption") != -1 {
		t.Error("Name, Class and PropKind of none are empty")
	}
	f := c.Find("Button1")
	if !f.IsNone() || f.Name() != "Button1" {
		t.Errorf("Find on none: %+v", f)
	}
	if _, ok := c.Lookup("Button1"); ok {
		t.Error("Lookup on none finds nothing")
	}
	if err := f.SetStr("Caption", "x"); err == nil || !strings.Contains(err.Error(), "component not found (Button1)") {
		t.Errorf("a failed Find names what it looked for: %v", err)
	}
	if !c.Form().IsNone() {
		t.Error("the form of none is none")
	}

	// The typed wrappers panic with the *Error, not with a nil dereference.
	func() {
		defer func() {
			r := recover()
			e, ok := r.(*Error)
			if !ok || e.Code != ErrNoComponent {
				t.Errorf("MustCall on none panicked with %v", r)
			}
		}()
		c.MustCall("Add")
	}()

	var ev Event
	if ev.Kind() != ArgsNone || ev.ArgsType() != "" {
		t.Error("the zero Event has no arguments")
	}
	if _, err := ev.Get("x"); err == nil || !strings.Contains(err.Error(), "no arguments") {
		t.Errorf("Event.Get: %v", err)
	}
	if err := ev.Set("x", Int(1)); err == nil {
		t.Error("Event.Set on the zero Event fails")
	}
}

const createRFM = "object Form1: Form\n  Caption = 'Form1'\n  OnCreate = FormCreate\n  object Label1: Label\n    Caption = 'Label1'\n  end\nend\n"

// OnCreate fires while LoadForm runs: LoadFormThen runs it after the caller
// filled its struct (the generated CreateForm1), LoadForm cannot.
func TestOnCreateSeesTheFilledForm(t *testing.T) {
	for _, then := range []bool{false, true} {
		app, err := NewApp(Options{WidgetSet: "nogui"})
		if err != nil {
			t.Skip("no CCL library to run against:", err)
		}
		must(RegisterForm(app))
		must(RegisterLabel(app))
		var label Component
		var sawNone, fired bool
		must(app.RegisterMethod("FormCreate", func(ev Event) {
			fired = true
			sawNone = label.IsNone()
		}))
		fill := func(root Component) { label = root.Find("Label1") }
		if then {
			_, err = app.LoadFormThen(createRFM, fill)
		} else {
			var root Component
			root, err = app.LoadForm(createRFM)
			fill(root)
		}
		if err != nil {
			t.Fatal(err)
		}
		if !fired {
			t.Fatalf("then=%v: OnCreate did not fire", then)
		}
		if then && sawNone {
			t.Error("LoadFormThen: OnCreate ran before the form struct was filled")
		}
		if !then && !sawNone {
			t.Log("note: this CCL fires OnCreate after LoadForm returns")
		}
		if label.IsNone() {
			t.Error("Label1 not found")
		}
		app.Close()
	}
}
