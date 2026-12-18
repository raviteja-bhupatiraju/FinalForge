package ccl

import (
	"fmt"
	"os"
	"reflect"
	"strings"
)

var (
	componentType = reflect.TypeOf(Component{})
	eventType     = reflect.TypeOf(Event{})
	errorType     = reflect.TypeOf((*error)(nil)).Elem()
)

// methodKey is how CCL compares handler names: without case or underscores
// (button1_click and Button1Click are one handler).
func methodKey(name string) string {
	return strings.ToLower(strings.ReplaceAll(name, "_", ""))
}

// BindHandlers registers, for each method name a form's .rfm names
// (OnClick = Button1Click), the method of handlers with that name (compared
// without case or underscores), before the form loads.  Methods the
// handlers lack stay unbound.
//
// A handler method takes, in any order and each when it wants it:
//
//	form     the form value passed here (*Form1)
//	sender   a typed class (ccl.Button) or ccl.Component
//	args     the event's arguments (ccl.KeyArgs...) or ccl.Event, which has them all
//
// and may return an error, which is reported on stderr:
//
//	func (h *Form1Handlers) Button1Click(form *Form1, sender ccl.Button) { ... }
func (a *App) BindHandlers(handlers any, form any, methods []string) error {
	hv := reflect.ValueOf(handlers)
	if !hv.IsValid() {
		return nil
	}
	ht := hv.Type()
	byKey := map[string]int{}
	for i := 0; i < ht.NumMethod(); i++ {
		byKey[methodKey(ht.Method(i).Name)] = i
	}
	var formType reflect.Type
	if form != nil {
		formType = reflect.TypeOf(form)
	}
	for _, name := range methods {
		i, ok := byKey[methodKey(name)]
		if !ok {
			continue
		}
		mv := hv.Method(i)
		mt := mv.Type()
		adapters := make([]func(Event) reflect.Value, mt.NumIn())
		for p := range adapters {
			ad, err := adapter(mt.In(p), formType, form)
			if err != nil {
				return fmt.Errorf("ccl: handler %s.%s parameter %d: %w", ht, ht.Method(i).Name, p+1, err)
			}
			adapters[p] = ad
		}
		hname := ht.Method(i).Name
		returnsError := mt.NumOut() > 0 && mt.Out(mt.NumOut()-1) == errorType
		err := a.RegisterMethod(name, func(ev Event) {
			in := make([]reflect.Value, len(adapters))
			for p, ad := range adapters {
				in[p] = ad(ev)
			}
			out := mv.Call(in)
			if returnsError && !out[len(out)-1].IsNil() {
				fmt.Fprintf(os.Stderr, "ccl: handler %s failed: %v\n", hname, out[len(out)-1].Interface())
			}
		})
		if err != nil {
			return err
		}
	}
	return nil
}

// adapter makes the argument for a handler parameter of type t.
func adapter(t, formType reflect.Type, form any) (func(Event) reflect.Value, error) {
	if formType != nil && formType.AssignableTo(t) {
		fv := reflect.ValueOf(form)
		return func(Event) reflect.Value { return fv }, nil
	}
	switch {
	case t == eventType:
		return func(ev Event) reflect.Value { return reflect.ValueOf(ev) }, nil
	case t == componentType:
		return func(ev Event) reflect.Value { return reflect.ValueOf(ev.Sender) }, nil
	case t.Kind() == reflect.Struct && t.NumField() > 0 && t.Field(0).Anonymous:
		switch t.Field(0).Type {
		case componentType: // a class: the sender as that class
			return func(ev Event) reflect.Value {
				v := reflect.New(t).Elem()
				v.Field(0).Set(reflect.ValueOf(ev.Sender))
				return v
			}, nil
		case eventType: // an arguments type
			return func(ev Event) reflect.Value {
				v := reflect.New(t).Elem()
				v.Field(0).Set(reflect.ValueOf(ev))
				return v
			}, nil
		}
	}
	return nil, fmt.Errorf("type %s is not the form, a class, an arguments type, ccl.Component or ccl.Event", t)
}
