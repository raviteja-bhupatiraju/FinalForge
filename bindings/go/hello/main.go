// A form designed in Final Forge (hello.rfm), driven from Go.
//
//	CGO_LDFLAGS="/path/to/libccl.a -ldl -lgcc_s -lutil -lrt -lpthread -lm -lc" go build
//	./hello              # the window (GTK on Linux, Win32 on Windows)
//	./hello --selftest   # headless: fills the edit, clicks, checks the label
//
// build.sh does that with the CCL C library (see its header).  The form
// type below is what Final Forge generates into unit1_form.go for a designed
// form; the handlers are methods named as the .rfm names them.
package main

import (
	_ "embed"
	"fmt"
	"os"
	"strings"

	"ccl"
)

//go:embed hello.rfm
var helloRFM string

// HelloForm is the form and its components, typed.
type HelloForm struct {
	ccl.Form
	Edit1    ccl.Edit
	Button1  ccl.Button
	Label1   ccl.Label
	ListBox1 ccl.ListBox
}

// Handlers are what the form's events call (Button1Click -> Button1Click).
type Handlers struct {
	clicks int
}

func (h *Handlers) Button1Click(form *HelloForm, sender ccl.Button) {
	h.clicks++
	who := form.Edit1.Text()
	if who == "" {
		who = "stranger"
	}
	form.Label1.SetCaption(fmt.Sprintf("Hello, %s! (#%d)", who, h.clicks))
	form.ListBox1.Add(who) // a method: Items.Add
}

// Typed arguments: ccl.KeyArgs.
func (h *Handlers) Edit1KeyDown(form *HelloForm, sender ccl.Edit, args ccl.KeyArgs) {
	if args.Key() == 13 { // Enter greets
		form.Button1.Click()
	}
}

func (h *Handlers) FormCloseQuery(form *HelloForm, sender ccl.Form, args ccl.CloseQueryArgs) {
	args.SetCanClose(true)
}

func create(app *ccl.App, h *Handlers) (*HelloForm, error) {
	f := &HelloForm{}
	if err := app.BindHandlers(h, f, []string{"Button1Click", "Edit1KeyDown", "FormCloseQuery"}); err != nil {
		return nil, err
	}
	root, err := app.LoadForm(helloRFM)
	if err != nil {
		return nil, err
	}
	f.Form = ccl.AsForm(root)
	f.Edit1 = ccl.AsEdit(root.Find("Edit1"))
	f.Button1 = ccl.AsButton(root.Find("Button1"))
	f.Label1 = ccl.AsLabel(root.Find("Label1"))
	f.ListBox1 = ccl.AsListBox(root.Find("ListBox1"))
	return f, nil
}

func check(err error) {
	if err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
}

func expect(ok bool, what string) {
	if !ok {
		fmt.Fprintln(os.Stderr, "selftest failed:", what)
		os.Exit(1)
	}
}

func main() {
	selftest := len(os.Args) > 1 && os.Args[1] == "--selftest"
	opts := ccl.Options{}
	if selftest {
		opts.WidgetSet = "nogui"
	}
	app, err := ccl.NewApp(opts)
	check(err)
	defer app.Close()
	// Only the classes the form uses are registered, and so linked in.
	for _, register := range []func(*ccl.App) error{ccl.RegisterForm, ccl.RegisterEdit, ccl.RegisterButton, ccl.RegisterLabel, ccl.RegisterListBox} {
		check(register(app))
	}
	h := &Handlers{}
	form, err := create(app, h)
	check(err)

	// A closure handler, bound in code (no .rfm entry needed).
	form.Edit1.OnChange(func(sender ccl.Edit) { form.Button1.SetEnabled(true) })

	if selftest {
		form.Edit1.SetText("Go")
		check(form.Button1.Click())
		expect(form.Label1.Caption() == "Hello, Go! (#1)", "caption: "+form.Label1.Caption())
		form.Edit1.SetText("")
		check(form.Button1.Click())
		expect(form.Label1.Caption() == "Hello, stranger! (#2)", "caption: "+form.Label1.Caption())
		// Methods by name, typed: the list box's items.
		lb := form.ListBox1
		expect(strings.Join(lb.Items(), ",") == "Go,stranger", fmt.Sprint(lb.Items()))
		expect(lb.Count() == 2 && lb.IndexOf("stranger") == 1, "count/indexOf")
		lb.Delete(0)
		expect(lb.Item(0) == "stranger", "item")
		// Generic access by path (errors returned), and the typed layer (panics).
		check(form.Label1.SetStr("Font.Size", "14"))
		n, err := form.Label1.GetInt("Font.Size")
		check(err)
		expect(n == 14, "Font.Size")
		_, err = form.Label1.GetStr("NoSuchProp")
		expect(err != nil, "an unknown property is an error")
		fmt.Println("expected error:", err)
		func() {
			defer func() { fmt.Println("expected panic:", recover()) }()
			lb.Item(7)
			expect(false, "Item(7) should fail")
		}()
		fmt.Println("selftest ok:", form.Label1.Caption(), "| classes: Form Edit Button Label ListBox")
		return
	}
	if demo := os.Getenv("CCL_DEMO"); demo != "" { // pre-fill and click (for screenshots)
		form.Edit1.SetText(demo)
		check(form.Button1.Click())
	}
	check(form.ShowForm())
	check(app.Run())
}
