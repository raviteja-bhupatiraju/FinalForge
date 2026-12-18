//! What every language's form units owe the user's files, one table for all of them: a unit or a form that cannot be
//! read is an error and stays as it is, a rename touches the handler and nothing else of the same name, the line endings
//! stay, and a file is replaced whole.
use std::path::{Path, PathBuf};

use crate::support_ide::scratch_in;
use final_forge::lang::FormUnits;
use final_forge::lang::craw_forms::CrawUnits;
use final_forge::lang::go_forms::GoUnits;
use final_forge::lang::haskell_forms::HaskellUnits;
use final_forge::lang::nim::NimUnits;
use final_forge::lang::ocaml_forms::OcamlUnits;
use final_forge::lang::rust::RustUnits;
use final_forge::lang::zig::ZigUnits;

const RFM: &str = "object Form1: Form\n  object Button1: Button\n    OnClick = save\n  end\nend\n";

/// A language, and a unit whose handler `old` becomes `new`.
struct Case {
    name: &'static str,
    units: &'static dyn FormUnits,
    /// Whether it generates code from the `.rfm` (Craw runs the form itself).
    reads_form: bool,
    old: &'static str,
    new: &'static str,
    /// Another handler of the unit: a name that is taken.
    taken: &'static str,
    before: &'static str,
    after: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "go",
        units: &GoUnits,
        reads_form: true,
        old: "Save",
        new: "Store",
        taken: "Other",
        before: GO_BEFORE,
        after: GO_AFTER,
    },
    Case {
        name: "zig",
        units: &ZigUnits,
        reads_form: true,
        old: "save",
        new: "store",
        taken: "other",
        before: ZIG_BEFORE,
        after: ZIG_AFTER,
    },
    Case {
        name: "nim",
        units: &NimUnits,
        reads_form: true,
        old: "save",
        new: "store",
        taken: "other",
        before: NIM_BEFORE,
        after: NIM_AFTER,
    },
    Case {
        name: "haskell",
        units: &HaskellUnits,
        reads_form: true,
        old: "save",
        new: "store",
        taken: "other",
        before: HASKELL_BEFORE,
        after: HASKELL_AFTER,
    },
    Case {
        name: "ocaml",
        units: &OcamlUnits,
        reads_form: true,
        old: "save",
        new: "store",
        taken: "other",
        before: OCAML_BEFORE,
        after: OCAML_AFTER,
    },
    Case {
        name: "rust",
        units: &RustUnits,
        reads_form: true,
        old: "save",
        new: "store",
        taken: "other",
        before: RUST_BEFORE,
        after: RUST_AFTER,
    },
    Case {
        name: "rust-functions",
        units: &RustUnits,
        reads_form: true,
        old: "Save",
        new: "Store",
        taken: "Other",
        before: RUST_FUNCTIONS_BEFORE,
        after: RUST_FUNCTIONS_AFTER,
    },
    Case {
        name: "craw",
        units: &CrawUnits,
        reads_form: false,
        old: "save",
        new: "store",
        taken: "other",
        before: CRAW_BEFORE,
        after: CRAW_AFTER,
    },
];

const GO_BEFORE: &str = r#"package main

import "ccl"

type Doc struct{ Name string }

// Save handles the file.
func (d *Doc) Save(p *Page) {
}

type Form1Handlers struct {
	doc *Doc
}

// Save handles `OnClick`.
func (h *Form1Handlers) Save(form *Form1, sender ccl.Button) {
	h.doc.Save(nil)
}

func (h *Form1Handlers) Other(form *Form1, sender ccl.Button) {
	h.Save(form, sender)
	again := h.Save // a method value of h.Save
	again(form, sender)
	doc := h.doc
	doc.Save(nil)
	println("h.Save")
}

func (d *Doc) Both(h *Form1Handlers) {
	d.Save(nil)
	h.Save(nil, ccl.Button{})
}

func shadowed(h *Form1Handlers) {
	for _, h := range docs() {
		h.Save(nil)
	}
}
"#;
const GO_AFTER: &str = r#"package main

import "ccl"

type Doc struct{ Name string }

// Save handles the file.
func (d *Doc) Save(p *Page) {
}

type Form1Handlers struct {
	doc *Doc
}

// Store handles `OnClick`.
func (h *Form1Handlers) Store(form *Form1, sender ccl.Button) {
	h.doc.Save(nil)
}

func (h *Form1Handlers) Other(form *Form1, sender ccl.Button) {
	h.Store(form, sender)
	again := h.Store // a method value of h.Save
	again(form, sender)
	doc := h.doc
	doc.Save(nil)
	println("h.Save")
}

func (d *Doc) Both(h *Form1Handlers) {
	d.Save(nil)
	h.Store(nil, ccl.Button{})
}

func shadowed(h *Form1Handlers) {
	for _, h := range docs() {
		h.Save(nil)
	}
}
"#;

const ZIG_BEFORE: &str = r#"const ccl = @import("ccl");
const cls = ccl.classes;
pub const Form1 = @import("unit1_form.zig").Form1;

const Doc = struct {
    pub fn save(self: *Doc) void {
        _ = self;
    }
};

pub const Handlers = struct {
    doc: Doc = .{},

    /// Handles `OnClick`.
    pub fn save(self: *Handlers, form: Form1, sender: cls.Button) !void {
        _ = form;
        _ = sender;
        self.doc.save();
    }

    pub fn other(self: *Handlers, form: Form1, sender: cls.Button) !void {
        try self.save(form, sender); // self.save
        try save(self, form, sender);
        try Handlers.save(self, form, sender);
        self.doc.save();
        const options = .{ .save = true };
        _ = options;
    }
};

fn both(doc: *Doc, h: *Handlers, form: Form1, sender: cls.Button) !void {
    doc.save();
    try h.save(form, sender);
}
"#;
const ZIG_AFTER: &str = r#"const ccl = @import("ccl");
const cls = ccl.classes;
pub const Form1 = @import("unit1_form.zig").Form1;

const Doc = struct {
    pub fn save(self: *Doc) void {
        _ = self;
    }
};

pub const Handlers = struct {
    doc: Doc = .{},

    /// Handles `OnClick`.
    pub fn store(self: *Handlers, form: Form1, sender: cls.Button) !void {
        _ = form;
        _ = sender;
        self.doc.save();
    }

    pub fn other(self: *Handlers, form: Form1, sender: cls.Button) !void {
        try self.store(form, sender); // self.save
        try store(self, form, sender);
        try Handlers.store(self, form, sender);
        self.doc.save();
        const options = .{ .save = true };
        _ = options;
    }
};

fn both(doc: *Doc, h: *Handlers, form: Form1, sender: cls.Button) !void {
    doc.save();
    try h.store(form, sender);
}
"#;

const NIM_BEFORE: &str = r#"import unit1_form
export unit1_form

type Doc = object
  save: bool

proc save(doc: Doc) =
  discard

proc save(self: Form1; sender: Button)

proc save(self: Form1; sender: Button) =
  ## Handles `OnClick`.
  let doc = Doc(save: true)
  doc.save()
  save(doc)

proc other(self: Form1; sender: Button) =
  self.save(sender) # self.save
  save(self, sender)
  self.save sender
  var save = 1
  echo save, "save"

proc shadowed(self: Form1) =
  for self in docs():
    self.save()

# rust-studio: the form's create, binding the handlers above to its events (keep it last)
bindHandlers(Form1)
"#;
const NIM_AFTER: &str = r#"import unit1_form
export unit1_form

type Doc = object
  save: bool

proc save(doc: Doc) =
  discard

proc store(self: Form1; sender: Button)

proc store(self: Form1; sender: Button) =
  ## Handles `OnClick`.
  let doc = Doc(save: true)
  doc.save()
  save(doc)

proc other(self: Form1; sender: Button) =
  self.store(sender) # self.save
  store(self, sender)
  self.store sender
  var save = 1
  echo save, "save"

proc shadowed(self: Form1) =
  for self in docs():
    self.save()

# rust-studio: the form's create, binding the handlers above to its events (keep it last)
bindHandlers(Form1)
"#;

const HASKELL_BEFORE: &str = r#"module Unit1
  ( save
  , other
  ) where

import qualified Doc
import Unit1Form

-- | Handles @OnClick@ (@save@ in the form).
save :: Form1 -> Button -> IO ()
save form _sender = do
  Doc.save (document form)
  putStrLn "save" -- save

other :: Form1 -> Button -> IO ()
other form sender = do
  save form sender
  done <- again (save form) >>= \x -> pure x
  if done then save form sender else pure ()

again :: IO () -> IO Bool
again act = act >> pure True

guarded :: Bool -> IO ()
guarded ok | ok = other undefined undefined
           | otherwise = save undefined undefined

local :: Int -> Int
local n = save n
  where save x = x + 1

pattern' :: Maybe (IO ()) -> IO ()
pattern' m = case m of
  Just save -> save
  Nothing -> pure ()

field :: Doc.Doc -> Doc.Doc
field d = d { save = True }
"#;
const HASKELL_AFTER: &str = r#"module Unit1
  ( store
  , other
  ) where

import qualified Doc
import Unit1Form

-- | Handles @OnClick@.
store :: Form1 -> Button -> IO ()
store form _sender = do
  Doc.save (document form)
  putStrLn "save" -- save

other :: Form1 -> Button -> IO ()
other form sender = do
  store form sender
  done <- again (store form) >>= \x -> pure x
  if done then store form sender else pure ()

again :: IO () -> IO Bool
again act = act >> pure True

guarded :: Bool -> IO ()
guarded ok | ok = other undefined undefined
           | otherwise = store undefined undefined

local :: Int -> Int
local n = save n
  where save x = x + 1

pattern' :: Maybe (IO ()) -> IO ()
pattern' m = case m of
  Just save -> save
  Nothing -> pure ()

field :: Doc.Doc -> Doc.Doc
field d = d { save = True }
"#;

const OCAML_BEFORE: &str = r#"type doc = { save : bool; name : string }

let save (self : Unit1_form.t) (_sender : Ccl.Button.t) =
  (* Handles OnClick, see save. *)
  Doc.save self;
  print_endline "save"

let () = Unit1_form.on "save" (fun self ev -> save self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let other (self : Unit1_form.t) (sender : Ccl.Button.t) =
  let doc = { save = true; name = "x" } in
  if doc.save then save self sender;
  List.iter (save self) [ sender ]

let () = Unit1_form.on "other" (fun self ev -> other self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let local n =
  let save x = x + 1 in
  save n

let matched m = match m with Some save -> save | None -> 0

(* rust-studio: the form's create, linking this unit before the form exists (keep it last) *)
let create = Unit1_form.create
"#;
const OCAML_AFTER: &str = r#"type doc = { save : bool; name : string }

let store (self : Unit1_form.t) (_sender : Ccl.Button.t) =
  (* Handles OnClick, see save. *)
  Doc.save self;
  print_endline "save"

let () = Unit1_form.on "store" (fun self ev -> store self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let other (self : Unit1_form.t) (sender : Ccl.Button.t) =
  let doc = { save = true; name = "x" } in
  if doc.save then store self sender;
  List.iter (store self) [ sender ]

let () = Unit1_form.on "other" (fun self ev -> other self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let local n =
  let save x = x + 1 in
  save n

let matched m = match m with Some save -> save | None -> 0

(* rust-studio: the form's create, linking this unit before the form exists (keep it last) *)
let create = Unit1_form.create
"#;

const RUST_BEFORE: &str = r#"use ccl::prelude::*;

struct Doc {
    save: bool,
}

impl Doc {
    fn save(&mut self) {
        self.save = true;
    }
    fn twice(&mut self) {
        self.save();
        self.save();
    }
}

ccl::form! {
    pub Form1 in "unit1.rfm" {
        Button1: Button,
    }
}

#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick`.
    fn save(&mut self, sender: &mut Button) {
        let mut doc = Doc { save: false };
        doc.save();
    }

    /// Handles `OnClick`.
    fn other(&mut self, sender: &mut Button) {
        self.save(sender); // self.save
        Self::save(self, sender);
        let save = "save";
        println!("{save}");
    }
}

fn both(doc: &mut Doc, form: &mut Form1, sender: &mut Button) {
    doc.save();
    form.save(sender);
    Form1::save(form, sender);
    Doc::save(doc);
}
"#;
const RUST_AFTER: &str = r#"use ccl::prelude::*;

struct Doc {
    save: bool,
}

impl Doc {
    fn save(&mut self) {
        self.save = true;
    }
    fn twice(&mut self) {
        self.save();
        self.save();
    }
}

ccl::form! {
    pub Form1 in "unit1.rfm" {
        Button1: Button,
    }
}

#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick`.
    fn store(&mut self, sender: &mut Button) {
        let mut doc = Doc { save: false };
        doc.save();
    }

    /// Handles `OnClick`.
    fn other(&mut self, sender: &mut Button) {
        self.store(sender); // self.save
        Self::store(self, sender);
        let save = "save";
        println!("{save}");
    }
}

fn both(doc: &mut Doc, form: &mut Form1, sender: &mut Button) {
    doc.save();
    form.store(sender);
    Form1::store(form, sender);
    Doc::save(doc);
}
"#;

const RUST_FUNCTIONS_BEFORE: &str = r#"use ccl::prelude::*;
use ccl::MethodTable;

impl Doc {
    pub fn save(&mut self) {}
}

pub fn register(methods: &mut MethodTable) {
    methods.register_for("Save", save);
    methods.register_for("Other", other);
    // rust-studio: new handlers are registered above this line
}

pub fn save(app: &mut App, sender: &mut Button, args: &mut ()) {
    Doc::default().save();
}

pub fn other(app: &mut App, sender: &mut Button, args: &mut ()) {
    save(app, sender, args); // save(app)
    Doc::default().save();
}

pub fn local(n: u32) -> u32 {
    let save = |x: u32| x + 1;
    save(n)
}
"#;
const RUST_FUNCTIONS_AFTER: &str = r#"use ccl::prelude::*;
use ccl::MethodTable;

impl Doc {
    pub fn save(&mut self) {}
}

pub fn register(methods: &mut MethodTable) {
    methods.register_for("Store", store);
    methods.register_for("Other", other);
    // rust-studio: new handlers are registered above this line
}

pub fn store(app: &mut App, sender: &mut Button, args: &mut ()) {
    Doc::default().save();
}

pub fn other(app: &mut App, sender: &mut Button, args: &mut ()) {
    store(app, sender, args); // save(app)
    Doc::default().save();
}

pub fn local(n: u32) -> u32 {
    let save = |x: u32| x + 1;
    save(n)
}
"#;

const CRAW_BEFORE: &str = r#"import ui

component Doc:
    def save(self):
        self.saved = True

def save(sender):
    doc = Doc()
    doc.save()
    print("save")

def other(sender):
    save(sender) # save(sender)
    print(f"save {save(sender)}")
    configure(sender, save=True)
    sender |> save

def method(self):
    self.save()

def local(n):
    save = n + 1
    return save

form = ui.load_form_text(TEXT, {"save": save, "other": other})
form.find("button1").Click += save
ui.run(form)
"#;
const CRAW_AFTER: &str = r#"import ui

component Doc:
    def save(self):
        self.saved = True

def store(sender):
    doc = Doc()
    doc.save()
    print("save")

def other(sender):
    store(sender) # save(sender)
    print(f"save {store(sender)}")
    configure(sender, save=True)
    sender |> store

def method(self):
    self.store()

def local(n):
    save = n + 1
    return save

form = ui.load_form_text(TEXT, {"store": store, "other": other})
form.find("button1").Click += store
ui.run(form)
"#;

/// A scratch folder with the case's form: the folder, the `.rfm` and the unit's path.
fn project(case: &Case, what: &str) -> (PathBuf, PathBuf, PathBuf) {
    final_forge::register_languages();
    let dir = scratch_in(
        "ff-form-units",
        &format!("{what}-{}", case.name),
        "project1",
    );
    std::fs::create_dir_all(&dir).unwrap();
    let rfm = case.units.create_project(&dir, "Form1").unwrap();
    std::fs::write(&rfm, RFM).unwrap();
    let unit = case.units.unit_path(&rfm);
    (dir, rfm, unit)
}

fn finish(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// What the IDE does to a unit, each by name.
type Edit = (&'static str, fn(&Case, &Path) -> std::io::Result<()>);
const EDITS: &[Edit] = &[
    ("sync", |c, unit| {
        c.units.sync_components(unit, "Form1", &[]).map(|_| ())
    }),
    ("add", |c, unit| {
        c.units
            .add_handler(unit, "Form1", "added", "OnClick", "()", "Button")
            .map(|_| ())
    }),
    ("rename", |c, unit| {
        c.units.rename_handler(unit, c.old, c.new).map(|_| ())
    }),
    ("remove", |c, unit| {
        c.units.remove_handler(unit, c.old).map(|_| ())
    }),
];

#[test]
fn a_unit_that_is_not_utf8_is_an_error_and_stays_as_it_is() {
    for case in CASES {
        let (dir, _, unit) = project(case, "latin1");
        let mut bytes = case.before.as_bytes().to_vec();
        bytes.extend(b"\n\xe9\xe8\n");
        for (what, edit) in EDITS {
            std::fs::write(&unit, &bytes).unwrap();
            let result = edit(case, &unit);
            assert!(
                std::fs::read(&unit).unwrap() == bytes,
                "{} {what}: the unit was rewritten",
                case.name
            );
            // Craw generates nothing: there is no unit to bring up to date.
            assert!(
                result.is_err() || (*what == "sync" && !case.reads_form),
                "{} {what}: no error",
                case.name
            );
        }
        finish(&dir);
    }
}

#[cfg(unix)]
#[test]
fn a_unit_that_may_not_be_read_is_an_error_and_stays_as_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |file: &Path, mode: u32| {
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    for case in CASES {
        let (dir, _, unit) = project(case, "denied");
        for (what, edit) in EDITS {
            std::fs::write(&unit, case.before).unwrap();
            // Writable, so that only the failed read keeps it whole.
            mode(&unit, 0o200);
            assert!(
                std::fs::read(&unit).is_err(),
                "this test cannot run as root"
            );
            let result = edit(case, &unit);
            mode(&unit, 0o600);
            assert!(
                std::fs::read_to_string(&unit).unwrap() == case.before,
                "{} {what}: the unit was rewritten",
                case.name
            );
            assert!(
                result.is_err() || (*what == "sync" && !case.reads_form),
                "{} {what}: no error",
                case.name
            );
        }
        finish(&dir);
    }
}

#[test]
fn a_form_that_cannot_be_read_is_an_error_and_changes_nothing() {
    for case in CASES.iter().filter(|c| c.reads_form) {
        let (dir, rfm, unit) = project(case, "form");
        case.units.sync_components(&unit, "Form1", &[]).unwrap();
        let mut bytes = RFM.as_bytes().to_vec();
        bytes.extend(b"\xe9");
        let main = case.units.main_file(&dir).unwrap();
        let files: Vec<PathBuf> = case
            .units
            .generated_files(&unit)
            .into_iter()
            .chain([unit.clone(), main])
            .collect();
        std::fs::write(&unit, case.before).unwrap();
        // An empty handler, which may be removed.
        case.units
            .add_handler(&unit, "Form1", "extra", "OnClick", "()", "Button")
            .unwrap();
        std::fs::write(&rfm, &bytes).unwrap();
        let read = || -> Vec<Vec<u8>> { files.iter().map(|f| std::fs::read(f).unwrap()).collect() };
        let before = read();
        let project_edits: [Edit; 2] = [
            ("project", |c, unit| {
                let (dir, rfm) = project_of(unit);
                c.units
                    .ensure_project_files(&dir, &rfm, "Form1")
                    .map(|_| ())
            }),
            ("list", |c, unit| {
                let (dir, rfm) = project_of(unit);
                c.units
                    .add_project_unit(&dir, &rfm, "Form1", false)
                    .map(|_| ())
            }),
        ];
        // What generates code from the form: handlers of Rust's units are in the unit alone, Nim's and OCaml's are
        // found there when the program runs.
        let generates = |what: &str| match case.name {
            "rust" | "rust-functions" => what == "sync",
            "nim" | "ocaml" => what == "sync" || what == "add",
            _ => what != "remove",
        };
        let remove: Edit = ("remove", |c, unit| {
            c.units.remove_handler(unit, "extra").map(|_| ())
        });
        let edits = EDITS
            .iter()
            .filter(|(what, _)| generates(what))
            .chain(generates("rename").then_some(&remove));
        for (what, edit) in edits.chain(&project_edits) {
            let error = edit(case, &unit).map_or_else(|e| e.to_string(), |()| String::new());
            assert!(
                error.contains("unit1.rfm"),
                "{} {what}: the error names the form: {error:?}",
                case.name
            );
            assert!(read() == before, "{} {what}: a file changed", case.name);
        }
        // Without a form there is nothing to read: as for a new unit.
        std::fs::remove_file(&rfm).unwrap();
        case.units.sync_components(&unit, "Form1", &[]).unwrap();
        finish(&dir);
    }
}

#[test]
fn a_project_file_that_cannot_be_read_is_an_error_and_stays_as_it_is() {
    for (name, file) in [
        ("go", "go.mod"),
        ("nim", "config.nims"),
        ("rust", "Cargo.toml"),
        ("haskell", "src/Main.hs"),
    ] {
        let case = CASES.iter().find(|c| c.name == name).unwrap();
        let (dir, rfm, _) = project(case, "project-file");
        let ensure = || case.units.ensure_project_files(&dir, &rfm, "Form1");
        ensure().unwrap();
        let mut bytes = std::fs::read(dir.join(file)).unwrap();
        bytes.extend(b"\xe9\n");
        std::fs::write(dir.join(file), &bytes).unwrap();
        // The list of modules in Haskell's cabal file comes from `Main.hs`.
        let files = || -> Vec<Vec<u8>> {
            std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.is_file())
                .chain([dir.join(file)])
                .map(|p| std::fs::read(p).unwrap())
                .collect()
        };
        let before = files();
        let error = ensure().map_or_else(|e| e.to_string(), |_| String::new());
        assert!(files() == before, "{name}: a file was rewritten");
        assert!(
            error.contains(Path::new(file).file_name().unwrap().to_str().unwrap()),
            "{name}: {error:?}"
        );
        finish(&dir);
    }
}

#[test]
fn an_ancestor_that_cannot_be_read_is_an_error() {
    // The languages whose code names the ancestor's unit.
    for case in CASES
        .iter()
        .filter(|c| ["zig", "nim", "rust"].contains(&c.name))
    {
        let (dir, rfm, unit) = project(case, "ancestor");
        std::fs::write(&rfm, "inherited Form1: Form2\nend\n").unwrap();
        std::fs::write(
            rfm.with_file_name("form2.rfm"),
            b"object Form2: Form\n  Caption = '\xe9'\nend\n",
        )
        .unwrap();
        let before = std::fs::read(&unit).unwrap();
        let error = case
            .units
            .sync_components(&unit, "Form1", &[])
            .map_or_else(|e| e.to_string(), |_| String::new());
        assert!(error.contains("form2.rfm"), "{}: {error:?}", case.name);
        assert!(
            std::fs::read(&unit).unwrap() == before,
            "{}: the unit changed",
            case.name
        );
        finish(&dir);
    }
}

/// The folder of the project of `unit`, and its form.
fn project_of(unit: &Path) -> (PathBuf, PathBuf) {
    let dir = unit
        .ancestors()
        .find(|d| d.file_name().is_some_and(|n| n == "project1"))
        .unwrap();
    (dir.to_path_buf(), unit.with_file_name("unit1.rfm"))
}

#[test]
fn renaming_a_handler_touches_only_the_handler() {
    for case in CASES {
        for eol in ["\n", "\r\n"] {
            let (dir, _, unit) = project(case, "rename");
            std::fs::write(&unit, case.before.replace('\n', eol)).unwrap();
            assert!(
                case.units
                    .rename_handler(&unit, case.old, case.new)
                    .unwrap(),
                "{}",
                case.name
            );
            let text = std::fs::read_to_string(&unit).unwrap();
            for (n, (got, want)) in text.split(eol).zip(case.after.split('\n')).enumerate() {
                assert_eq!(got, want, "{} line {} ({eol:?})", case.name, n + 1);
            }
            assert_eq!(text, case.after.replace('\n', eol), "{}", case.name);
            finish(&dir);
        }
    }
}

/// Pieces of code after a handler `save` that becomes `store`: `«save»` is the handler, any other `save` is not.
const PIECES: &[(&str, &[&str])] = &[
    (
        "zig",
        &[
            "\nfn local(doc: *Doc) void {\n    const f = &Handlers.«save»;\n    doc.save();\n    _ = f;\n}\n",
            "\nfn label(h: *const Handlers) u8 {\n    h.doc.save();\n    return save: {\n        break :save 1;\n    };\n}\n",
        ],
    ),
    (
        "nim",
        &[
            "\nproc more(self: Form1; doc: Doc) =\n  if doc.save: self.«save»(nil)\n  doc.save()\n  self.doc.save()\n",
            "\nproc others(self, other: Form1) =\n  self.«save»(nil)\n  self.save\n",
        ],
    ),
    (
        "haskell",
        &[
            "\nlist fs = [«save» f undefined | f <- fs]\n",
            "\ntwice f s = mapM_ (\\x -> «save» x s) [f] >> «save» f s\n",
            "\nlambda fs = mapM_ (\\save -> print save) fs\n",
            "\nbound f s = do\n  let r = «save» f s\n  x <- «save» f s\n  r >> pure x\n",
            "\nparam save = save 1\n",
            "\nnested f s = fmap (\\(Just save, _) -> save) (g (\"save\", 1))\n",
            "\npair = let (save, b) = (1, 2) in save + b\n",
            "\nquote' f s = f `«save»` s >> print 's' >> print '\"' >> «save» f s\n",
            "\n{- save {- save -} save -}\nrecord f = Doc.Doc { Doc.run = «save» f, Doc.name = \"save\" }\n",
        ],
    ),
    (
        "ocaml",
        &[
            "\nlet piped self s = s |> «save» self\n",
            "\nlet labeled ~save x = save x\n",
            "\nlet label self s = f ~save:(«save» self) s\n",
            "\nlet pair p = let (save, b) = p in save + b\n",
            "\nlet updated d self = { d with save = «save» self }\n",
            "\nlet matched self s = match «save» self s with () -> «save» self s\n",
            "\nlet rest = function save :: _ -> save | [] -> 0\n",
        ],
    ),
    (
        "rust",
        &[
            "\nfn passed(form: &mut Form1, s: &mut Button) {\n    both(&mut Doc::new(), form, s);\n    [1].iter().for_each(|_| form.«save»(s));\n}\n",
            "\nfn shadowed(form: &mut Form1) {\n    let form = Doc { save: true };\n    form.save();\n}\n",
            "\nfn closure(form: &mut Form1) {\n    docs().for_each(|form| form.save());\n}\n",
            "\nimpl Form1 {\n    fn more(&mut self, s: &mut Button) {\n        self.doc.save();\n        self.«save»(s);\n    }\n}\n",
            "\nimpl Iterator for Doc {\n    fn next(&mut self) {\n        self.save()\n    }\n}\n",
        ],
    ),
    (
        "rust-functions",
        &[
            "\nfn arms(x: u8) -> Handler {\n    match x {\n        0 => «save»,\n        1 => other,\n        _ => self::«save»,\n    }\n}\n",
            "\nfn arm(x: Option<u8>) -> u8 {\n    match x {\n        Some(save) => save,\n        None => 0,\n    }\n}\n",
            "\nfn parameter(save: u8) -> u8 {\n    save\n}\n",
            "\nfn field(d: Doc) -> Doc {\n    Doc { save: wrap(«save»), ..d }\n}\n",
            "\nfn lent() {\n    run(&mut «save», |x| «save»(x), || «save»(1));\n    other::save();\n}\n",
            "\nmod tests {\n    use super::*;\n    fn one() {\n        «save»(1);\n        super::«save»(1);\n        self::save(1);\n    }\n}\n",
        ],
    ),
    (
        "craw",
        &[
            "\ndef passed(form):\n    form.on(«save», x => x)\n    return [«save»(x) for x in form]\n",
            "\ndef lambdas(xs):\n    xs.map(save => save + 1)\n",
            "\ndef pairs(xs):\n    xs.map((save, b) => save + b)\n",
            "\ndef defaults(a=1, save=2):\n    return save\n",
            "\ndef default(cb=«save»):\n    return cb\n",
            "\ndef wrapped(\n    a,\n    save,\n):\n    return save\n",
            "\ndef short(x) = «save»(x)\n",
            "\ndef unpack(p):\n    a, save = p\n    return save\n",
            "\ndef raw(x):\n    \"\"\"save\n    save\"\"\"\n    return f\"save {«save»(x)}\"\n",
        ],
    ),
];

#[test]
fn renaming_a_handler_reads_the_code_around_the_name() {
    let mut wrong = Vec::new();
    for (name, pieces) in PIECES {
        let case = CASES.iter().find(|c| c.name == *name).unwrap();
        let (dir, _, unit) = project(case, "pieces");
        for piece in *pieces {
            let write = |word: &str| piece.replace("«save»", word);
            std::fs::write(&unit, format!("{}{}", case.before, write("save"))).unwrap();
            assert!(
                case.units
                    .rename_handler(&unit, case.old, case.new)
                    .unwrap()
            );
            let text = std::fs::read_to_string(&unit).unwrap();
            if text != format!("{}{}", case.after, write("store")) {
                wrong.push(format!("{name}:{}", text.replace(case.after, "")));
            }
        }
        finish(&dir);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_handler_is_not_renamed_to_a_name_that_is_taken() {
    for case in CASES {
        let (dir, _, unit) = project(case, "taken");
        std::fs::write(&unit, case.before).unwrap();
        assert!(
            !case
                .units
                .rename_handler(&unit, case.old, case.taken)
                .unwrap(),
            "{}",
            case.name
        );
        assert_eq!(
            std::fs::read_to_string(&unit).unwrap(),
            case.before,
            "{}",
            case.name
        );
        finish(&dir);
    }
}

#[test]
fn handler_edits_keep_windows_line_endings() {
    for case in CASES {
        let (dir, _, unit) = project(case, "crlf");
        std::fs::write(&unit, case.before.replace('\n', "\r\n")).unwrap();
        let check = |what: &str| {
            let text = std::fs::read_to_string(&unit).unwrap();
            assert!(
                text.contains("\r\n") && !text.replace("\r\n", "").contains('\n'),
                "{} {what}: {text:?}",
                case.name
            );
        };
        case.units.sync_components(&unit, "Form1", &[]).unwrap();
        check("sync");
        case.units
            .add_handler(&unit, "Form1", "extra", "OnClick", "()", "Button")
            .unwrap();
        check("add");
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            case.units.handler_line(&text, "extra").is_some(),
            "{}: {text}",
            case.name
        );
        assert!(
            case.units.rename_handler(&unit, "extra", "spare").unwrap(),
            "{}",
            case.name
        );
        check("rename");
        assert!(
            case.units.remove_handler(&unit, "spare").unwrap(),
            "{}",
            case.name
        );
        check("remove");
        finish(&dir);
    }
}

#[cfg(unix)]
#[test]
fn a_unit_is_replaced_whole_and_keeps_its_link_and_mode() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    for case in CASES {
        let (dir, _, unit) = project(case, "atomic");
        let real = dir.join("real-unit");
        let _ = std::fs::remove_file(&unit);
        std::os::unix::fs::symlink(&real, &unit).unwrap();
        for (what, edit) in EDITS.iter().filter(|(what, _)| *what != "sync") {
            std::fs::write(&real, case.before).unwrap();
            if *what == "remove" {
                case.units
                    .add_handler(&unit, "Form1", "extra", "OnClick", "()", "Button")
                    .unwrap();
            }
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
            let before = (
                std::fs::read(&real).unwrap(),
                std::fs::metadata(&real).unwrap().ino(),
            );
            if *what == "remove" {
                assert!(case.units.remove_handler(&unit, "extra").unwrap());
            } else {
                edit(case, &unit).unwrap();
            }
            let meta = std::fs::metadata(&real).unwrap();
            assert!(
                std::fs::read(&real).unwrap() != before.0,
                "{} {what}: no change",
                case.name
            );
            assert!(
                std::fs::symlink_metadata(&unit).unwrap().is_symlink(),
                "{} {what}: the link is gone",
                case.name
            );
            assert_eq!(meta.permissions().mode() & 0o777, 0o640, "{}", case.name);
            assert_ne!(
                meta.ino(),
                before.1,
                "{} {what}: written in place",
                case.name
            );
        }
        // A file that may not be written is refused, not replaced.
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o440)).unwrap();
        let before = std::fs::read(&real).unwrap();
        assert!(
            case.units
                .add_handler(&unit, "Form1", "last", "OnClick", "()", "Button")
                .is_err(),
            "{}",
            case.name
        );
        assert_eq!(std::fs::read(&real).unwrap(), before, "{}", case.name);
        finish(&dir);
    }
}
