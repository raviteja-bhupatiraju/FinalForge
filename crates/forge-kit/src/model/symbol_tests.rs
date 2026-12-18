//! The symbol frontends on small multi-file projects, one per language:
//! the types found, their members, bases, implemented interfaces and the
//! relations between them.

use std::path::PathBuf;

use super::rust::RustFrontend;
use super::*;

/// Writes `files` into a fresh folder and reads them with `lang`'s frontend.
fn project(name: &str, files: &[(&str, &str)], lang: &str) -> (ProjectModel, PathBuf) {
    let dir = std::env::temp_dir()
        .join(format!("symfx-{}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    let fe = symbols::frontend(lang).unwrap_or_else(|| panic!("no frontend for {lang}"));
    (ProjectModel::scan(&dir, fe, &all), dir)
}

fn names(m: &Model) -> Vec<String> {
    let mut v: Vec<String> = m.types.iter().map(|t| t.decl.name.clone()).collect();
    v.sort();
    v
}

fn rel(m: &Model, from: &str, to: &str, kind: RelKind) -> bool {
    m.relations.iter().any(|r| {
        r.kind == kind
            && r.from.ends_with(&format!("::{from}"))
            && r.to.ends_with(&format!("::{to}"))
    })
}

fn ty<'a>(m: &'a Model, name: &str) -> &'a TypeInfo {
    m.find_by_name(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no type {name} in {:?}", names(m)))
}

fn method_names(t: &TypeInfo) -> Vec<String> {
    let mut v: Vec<String> = t
        .methods
        .iter()
        .map(|(m, _)| m.name.clone())
        .chain(t.decl.methods.iter().map(|m| m.name.clone()))
        .collect();
    v.sort();
    v
}

fn field_names(t: &TypeInfo) -> Vec<String> {
    t.decl.fields.iter().map(|f| f.name.clone()).collect()
}

#[test]
fn craw_classes_components_data_traits_and_impls() {
    let (pm, dir) = project(
        "craw",
        &[
            (
                "src/shapes.craw",
                "from util import helper\n\
# a comment\n\
component Control:\n    name = \"\"\n    event Click(sender)\n    published property caption = \"none\"\n    property area:\n        get:\n            return 1\n    def press(self):\n        self.Click(self)\n\n\
class Button extends Control with Clickable:\n    def __init__(self, label: str):\n        self.label = label\n        self.engine = Engine()\n    def draw(self, x, y: int) -> str:\n        return \"\"\n    def _hidden(self):\n        pass\n    def make():\n        pass\n\n\
data Point(x, y: int)\n\
struct Rect:\n    w: int\n    h: int\n\n\
trait Clickable:\n    def on_click(self)\n\n\
impl Clickable for Button:\n    def on_click(self):\n        pass\n\n\
class Engine:\n    power = 0\n\
def main():\n    pass\n",
            ),
            ("src/util.craw", "def helper():\n    pass\n"),
        ],
        "craw",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        ["Button", "Clickable", "Control", "Engine", "Point", "Rect"]
    );
    assert_eq!(ty(m, "Control").decl.stereotype(), "component");
    assert_eq!(ty(m, "Clickable").kind(), TypeKind::Trait);
    let b = ty(m, "Button");
    assert_eq!(field_names(b), ["label", "engine"]);
    assert_eq!(
        method_names(b),
        ["__init__", "_hidden", "draw", "make"].map(String::from)
    );
    assert!(
        b.impls
            .iter()
            .any(|i| i.trait_id.is_some() && i.methods.iter().any(|m| m.name == "on_click")),
        "the impl block is a realization"
    );
    let (make, _) = b.methods.iter().find(|(x, _)| x.name == "make").unwrap();
    assert!(make.is_static());
    let (hidden, _) = b.methods.iter().find(|(x, _)| x.name == "_hidden").unwrap();
    assert_eq!(hidden.vis.mark(), '#');
    let (draw, _) = b.methods.iter().find(|(x, _)| x.name == "draw").unwrap();
    assert_eq!(draw.ret.as_deref(), Some("str"));
    assert_eq!(draw.params.len(), 2);
    assert_eq!(field_names(ty(m, "Control")), ["name", "caption", "area"]);
    assert_eq!(method_names(ty(m, "Control")), ["Click", "press"]);
    assert_eq!(field_names(ty(m, "Point")), ["x", "y"]);
    assert_eq!(ty(m, "Point").decl.fields[1].ty, "int");
    assert_eq!(field_names(ty(m, "Rect")), ["w", "h"]);
    assert!(rel(m, "Button", "Control", RelKind::Generalization));
    assert!(rel(m, "Button", "Clickable", RelKind::Realization));
    assert!(
        rel(m, "Button", "Engine", RelKind::Composition),
        "{:?}",
        m.relations
    );
    assert_eq!(
        m.functions
            .iter()
            .map(|f| f.2.name.clone())
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with("::shapes") && d.to.ends_with("::util")),
        "{:?}",
        m.module_deps
    );
    assert!(pm.problem_files().is_empty());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn python_classes_protocols_enums_and_dataclasses() {
    let (pm, dir) = project(
        "py",
        &[
            (
                "models/base.py",
                "from abc import ABC, abstractmethod\nfrom typing import Protocol, Optional\nfrom dataclasses import dataclass\nfrom enum import Enum\n\n\
class Shape(ABC):\n    sides: int = 0\n    _cache = None\n    @abstractmethod\n    def area(self) -> float: ...\n    @staticmethod\n    def make(kind: str) -> \"Shape\":\n        return None\n    @property\n    def label(self) -> str:\n        return \"x\"\n\n\
@dataclass\nclass Circle(Shape, Drawable):\n    radius: float\n    center: Optional[Point] = None\n    def __init__(self, r: float, owner: Person):\n        self.owner = owner\n        self.items: list[Item] = []\n        self.__secret = 1\n    def area(self) -> float:\n        return 3.14\n    class Inner:\n        pass\n\n\
class Drawer(Protocol):\n    def draw(self) -> None: ...\n\n\
class Color(Enum):\n    RED = 1\n    GREEN = 2\n\n\
class Point:\n    x: int\n\nclass Person:\n    pass\n\nclass Item:\n    pass\n",
            ),
            ("models/__init__.py", ""),
            (
                "app/garage.py",
                "from models.base import Shape\nfrom ..models import base\n\nclass Square(Shape):\n    side: float\n\nclass Garage:\n    def __init__(self):\n        self.cars: list[Square] = []\n        self.owner = Person()\n",
            ),
            ("venv/lib/site-packages/junk.py", "class Junk:\n    pass\n"),
            ("build/gen.py", "class Built:\n    pass\n"),
        ],
        "python",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "Circle", "Color", "Drawer", "Garage", "Inner", "Item", "Person", "Point", "Shape",
            "Square"
        ]
        .map(String::from),
        "venv and build output are not the project's"
    );
    assert!(ty(m, "Shape").decl.is_abstract);
    assert_eq!(ty(m, "Shape").decl.stereotype(), "abstract class");
    assert_eq!(field_names(ty(m, "Shape")), ["sides", "_cache", "label"]);
    let sh = ty(m, "Shape");
    assert!(sh.decl.fields[2].doc == "property");
    assert!(
        sh.methods
            .iter()
            .find(|(x, _)| x.name == "make")
            .unwrap()
            .0
            .is_static()
    );
    assert!(
        sh.methods
            .iter()
            .find(|(x, _)| x.name == "area")
            .unwrap()
            .0
            .is_abstract
    );
    let c = ty(m, "Circle");
    assert_eq!(c.decl.stereotype(), "dataclass");
    assert_eq!(
        field_names(c),
        ["radius", "center", "owner", "items", "__secret"]
    );
    assert_eq!(c.decl.fields[1].ty, "Option<&Point>");
    assert_eq!(c.decl.fields[4].vis, Visibility::Private);
    assert_eq!(c.decl.supertraits, ["Shape", "Drawable"]);
    assert_eq!(ty(m, "Drawer").kind(), TypeKind::Trait);
    assert_eq!(ty(m, "Drawer").decl.stereotype(), "protocol");
    assert_eq!(ty(m, "Color").kind(), TypeKind::Enum);
    assert_eq!(ty(m, "Color").decl.variants.len(), 2);
    assert!(
        rel(m, "Square", "Shape", RelKind::Generalization),
        "{:?}",
        m.relations
    );
    assert!(rel(m, "Circle", "Shape", RelKind::Generalization));
    assert!(rel(m, "Circle", "Point", RelKind::Association));
    assert!(rel(m, "Circle", "Item", RelKind::Composition));
    assert!(rel(m, "Garage", "Square", RelKind::Composition));
    assert!(rel(m, "Garage", "Person", RelKind::Composition));
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with("::garage") && d.to.ends_with("::base")),
        "{:?}",
        m.module_deps
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn typescript_and_javascript_classes_interfaces_enums() {
    let (pm, dir) = project(
        "ts",
        &[
            (
                "src/animal.ts",
                "import { Base } from './base';\nexport abstract class Animal extends Base implements Walker, Eater {\n  static count = 0;\n  private name: string;\n  protected pets: Pet[] = [];\n  #secret = 1;\n  constructor(private owner: Person, public readonly id: number) { super(); }\n  abstract speak(): string;\n  public run(x: number): void {}\n  static create(): Animal { return null as any; }\n  get title(): string { return \"\"; }\n}\n\
export interface Walker extends Mover { speed: number; walk(n: number): void; home?: Person }\n\
export interface Mover { move(): void }\nexport interface Eater {}\n\
export enum Color { Red, Green = 2 }\n\
export type Pt = { x: number; y: Pet };\ntype Id = string;\n\
export class Person {}\nexport class Pet extends Animal {}\nexport function helper() {}\n",
            ),
            ("src/base.ts", "export class Base {}\n"),
            (
                "web/widget.js",
                "import x from './x.js';\nclass Widget extends Base {\n  field = 1;\n  #priv = 2;\n  static s = 3;\n  constructor() { super(); }\n  m() {}\n  static sm() {}\n}\n",
            ),
            ("node_modules/pkg/index.js", "class Dep {}\n"),
            ("dist/out.js", "class Built {}\n"),
        ],
        "javascript",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "Animal", "Base", "Color", "Eater", "Id", "Mover", "Person", "Pet", "Pt", "Walker",
            "Widget"
        ]
        .map(String::from)
    );
    let a = ty(m, "Animal");
    assert_eq!(a.decl.stereotype(), "abstract class");
    assert_eq!(
        field_names(a),
        ["count", "name", "pets", "secret", "owner", "id", "title"]
    );
    assert_eq!(a.decl.fields[1].vis, Visibility::Private);
    assert_eq!(
        a.decl.fields[2].vis,
        Visibility::Restricted("protected".into())
    );
    assert_eq!(a.decl.fields[3].vis, Visibility::Private);
    assert_eq!(a.decl.fields[2].ty, "Vec<Pet>");
    let speak = a.methods.iter().find(|(x, _)| x.name == "speak").unwrap();
    assert!(speak.0.is_abstract);
    assert!(
        a.methods
            .iter()
            .find(|(x, _)| x.name == "create")
            .unwrap()
            .0
            .is_static()
    );
    assert!(
        a.methods
            .iter()
            .find(|(x, _)| x.name == "run")
            .unwrap()
            .0
            .vis
            .is_public()
    );
    assert_eq!(ty(m, "Walker").kind(), TypeKind::Trait);
    assert_eq!(ty(m, "Walker").decl.stereotype(), "interface");
    assert_eq!(field_names(ty(m, "Walker")), ["speed", "home"]);
    assert_eq!(ty(m, "Walker").decl.methods.len(), 1);
    assert_eq!(ty(m, "Color").decl.variants.len(), 2);
    assert_eq!(ty(m, "Pt").kind(), TypeKind::Struct);
    assert_eq!(ty(m, "Id").kind(), TypeKind::Alias);
    assert!(rel(m, "Animal", "Walker", RelKind::Realization));
    assert!(rel(m, "Animal", "Eater", RelKind::Realization));
    assert!(rel(m, "Animal", "Base", RelKind::Generalization));
    assert!(rel(m, "Walker", "Mover", RelKind::Generalization));
    assert!(rel(m, "Pet", "Animal", RelKind::Generalization));
    assert!(rel(m, "Animal", "Pet", RelKind::Composition));
    assert!(rel(m, "Animal", "Person", RelKind::Composition));
    assert!(rel(m, "Widget", "Base", RelKind::Generalization));
    assert_eq!(field_names(ty(m, "Widget")), ["field", "priv", "s"]);
    assert!(
        ty(m, "Widget")
            .methods
            .iter()
            .find(|(x, _)| x.name == "sm")
            .unwrap()
            .0
            .is_static()
    );
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with("::animal") && d.to.ends_with("::base")),
        "{:?}",
        m.module_deps
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn go_structs_interfaces_embedding_and_receivers() {
    let (pm, dir) = project(
        "go",
        &[
            (
                "internal/store/user.go",
                "package store\n\nimport (\n\t\"fmt\"\n\t\"example.com/app/internal/util\"\n)\n\n\
type Reader interface {\n\tio.Closer\n\tRead(p []byte) (int, error)\n}\n\
type Base struct { ID int }\n\
type User struct {\n\tBase\n\t*Logger\n\tName string\n\ttags []Tag\n\towner *Owner\n\tm map[string]Item\n}\n\
type Logger struct{}\ntype Tag struct{}\ntype Owner struct{}\ntype Item struct{}\n\
type MyInt int\ntype Fn func(int) int\n\
func New() *User { return nil }\n",
            ),
            (
                "internal/store/methods.go",
                "package store\n\nfunc (u *User) Greet(x int) string { return \"\" }\nfunc (u User) name() string { return \"\" }\n",
            ),
            (
                "internal/util/util.go",
                "package util\n\ntype Helper struct{ n int }\n",
            ),
            ("vendor/x/x.go", "package x\ntype Vendored struct{}\n"),
        ],
        "go",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "Base", "Fn", "Helper", "Item", "Logger", "MyInt", "Owner", "Reader", "Tag", "User"
        ]
        .map(String::from)
    );
    let u = ty(m, "User");
    assert_eq!(field_names(u), ["Name", "tags", "owner", "m"]);
    assert_eq!(method_names(u), ["Greet", "name"]);
    assert_eq!(
        u.methods
            .iter()
            .find(|(x, _)| x.name == "name")
            .unwrap()
            .0
            .vis,
        Visibility::Private
    );
    assert_eq!(ty(m, "Reader").kind(), TypeKind::Trait);
    assert_eq!(ty(m, "Reader").decl.methods.len(), 1);
    assert_eq!(ty(m, "MyInt").kind(), TypeKind::Alias);
    assert!(
        rel(m, "User", "Base", RelKind::Generalization),
        "embedding: {:?}",
        m.relations
    );
    assert!(rel(m, "User", "Logger", RelKind::Generalization));
    assert!(rel(m, "User", "Tag", RelKind::Composition));
    assert!(
        rel(m, "User", "Owner", RelKind::Association)
            || rel(m, "User", "Owner", RelKind::Composition)
    );
    assert!(rel(m, "User", "Item", RelKind::Composition));
    assert!(
        m.module_deps.iter().any(|d| d.to.ends_with("::util")),
        "{:?}",
        m.module_deps
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn cpp_and_c_classes_structs_enums_and_out_of_class_methods() {
    let (pm, dir) = project(
        "cpp",
        &[
            (
                "include/shape.h",
                "#include <vector>\n#include \"point.h\"\nnamespace geo {\ntemplate <typename T>\nclass Shape : public Base, private Mixin {\npublic:\n  Shape();\n  virtual ~Shape();\n  virtual double area() const = 0;\n  static int count();\n  void inl(int a) { }\n  std::vector<Point*> pts;\n  Owner* owner;\nprotected:\n  int id;\nprivate:\n  double w[4];\n};\nclass Drawable { public: virtual void draw() = 0; };\nstruct P { int x; int y; };\nenum class Color { Red, Green };\n}\n",
            ),
            (
                "include/point.h",
                "struct Point { double x, y; };\nclass Base {};\nclass Mixin {};\nclass Owner {};\n",
            ),
            (
                "src/circle.cpp",
                "#include \"shape.h\"\nclass Circle : public geo::Shape<int> { public: double r; double area() const override; };\ndouble Circle::area() const { return 0; }\n",
            ),
            (
                "src/node.c",
                "#include \"util.h\"\nstruct Node { int v; struct Node *next; char name[8]; };\ntypedef struct { int a; Foo *foo; } Pair;\ntypedef struct Node NodeT;\nenum Kind { A, B };\nunion U { int i; float f; };\nint add(int a, int b) { return a+b; }\n",
            ),
            ("build/gen.cpp", "class Generated {};\n"),
            ("third_party/lib.h", "class ThirdParty {};\n"),
        ],
        "cpp",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "Base",
            "Circle",
            "Kind",
            "Mixin",
            "Node",
            "NodeT",
            "Owner",
            "Pair",
            "Point",
            "U",
            "geo::Color",
            "geo::Drawable",
            "geo::P",
            "geo::Shape"
        ]
        .map(String::from)
    );
    let s = ty(m, "Shape");
    assert_eq!(s.decl.stereotype(), "abstract class");
    assert_eq!(field_names(s), ["pts", "owner", "id", "w"]);
    assert_eq!(s.decl.fields[0].ty, "Vec<&Point>");
    assert_eq!(
        s.decl.fields[2].vis,
        Visibility::Restricted("protected".into())
    );
    assert_eq!(s.decl.fields[3].vis, Visibility::Private);
    assert!(
        s.methods
            .iter()
            .find(|(x, _)| x.name == "count")
            .unwrap()
            .0
            .is_static()
    );
    assert!(
        s.methods
            .iter()
            .find(|(x, _)| x.name == "area")
            .unwrap()
            .0
            .is_abstract
    );
    assert_eq!(
        ty(m, "Drawable").kind(),
        TypeKind::Trait,
        "all pure virtual: an interface"
    );
    assert_eq!(ty(m, "Color").decl.variants.len(), 2);
    assert_eq!(ty(m, "Kind").decl.variants.len(), 2);
    assert_eq!(ty(m, "U").kind(), TypeKind::Union);
    assert_eq!(field_names(ty(m, "Pair")), ["a", "foo"]);
    assert_eq!(field_names(ty(m, "Node")), ["v", "next", "name"]);
    assert!(rel(m, "Shape", "Base", RelKind::Generalization));
    assert!(rel(m, "Shape", "Mixin", RelKind::Generalization));
    assert!(rel(m, "Shape", "Owner", RelKind::Association));
    assert!(
        rel(m, "Circle", "Shape", RelKind::Generalization),
        "{:?}",
        m.relations
    );
    assert!(rel(m, "Node", "Node", RelKind::Association));
    assert!(
        ty(m, "Circle").methods.len() >= 2
            || method_names(ty(m, "Circle")).contains(&"area".to_string())
    );
    assert!(m.functions.iter().any(|f| f.2.name == "add"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn zig_structs_enums_unions_and_methods() {
    let (pm, dir) = project(
        "zig",
        &[
            (
                "src/vec.zig",
                "const std = @import(\"std\");\nconst Vec2 = struct {\n    x: f32 = 0,\n    y: f32,\n    const Self = @This();\n    pub fn len(self: Self) f32 { return 0; }\n    pub fn zero() Self { return .{ .x = 0, .y = 0 }; }\n    fn hidden(self: *Self) void {}\n};\npub const Color = enum { red, green, blue };\npub const Shape = union(enum) { circle: f32, rect: Vec2 };\npub const Player = struct { pos: Vec2, items: []Item, name: ?[]const u8 };\npub const Item = struct { id: u32 };\npub fn main() void {}\n",
            ),
            ("zig-cache/x.zig", "const Junk = struct {};\n"),
        ],
        "zig",
    );
    let m = &pm.model;
    assert_eq!(names(m), ["Color", "Item", "Player", "Shape", "Vec2"]);
    let v = ty(m, "Vec2");
    assert_eq!(field_names(v), ["x", "y"]);
    assert_eq!(method_names(v), ["hidden", "len", "zero"]);
    assert!(
        v.methods
            .iter()
            .find(|(x, _)| x.name == "zero")
            .unwrap()
            .0
            .is_static()
    );
    assert!(
        !v.methods
            .iter()
            .find(|(x, _)| x.name == "len")
            .unwrap()
            .0
            .is_static()
    );
    assert_eq!(
        v.methods
            .iter()
            .find(|(x, _)| x.name == "hidden")
            .unwrap()
            .0
            .vis,
        Visibility::Private
    );
    assert_eq!(ty(m, "Color").decl.variants.len(), 3);
    assert_eq!(ty(m, "Shape").kind(), TypeKind::Union);
    assert!(rel(m, "Player", "Vec2", RelKind::Composition));
    assert!(rel(m, "Player", "Item", RelKind::Composition));
    assert!(rel(m, "Shape", "Vec2", RelKind::Composition));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn nim_objects_inheritance_enums_concepts_and_procs() {
    let (pm, dir) = project(
        "nim",
        &[
            (
                "src/animals.nim",
                "import strutils, tables\ntype\n  Animal* = ref object of RootObj\n    name*: string\n    age: int\n  Dog* = ref object of Animal\n    owner: Person\n  Person = object\n    name: string\n    pets: seq[Animal]\n  Color = enum\n    red, green\n  Point = tuple[x, y: int]\n  Speaker = concept s\n    s.speak()\nmethod speak*(a: Animal): string = \"x\"\nproc newDog*(name: string): Dog = Dog(name: name)\nproc helper(p: Person) = discard\n",
            ),
            ("nimcache/x.nim", "type Junk = object\n"),
        ],
        "nim",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        ["Animal", "Color", "Dog", "Person", "Point", "Speaker"]
    );
    assert_eq!(field_names(ty(m, "Animal")), ["name", "age"]);
    assert_eq!(ty(m, "Animal").decl.fields[0].vis, Visibility::Public);
    assert_eq!(ty(m, "Animal").decl.fields[1].vis, Visibility::Private);
    assert_eq!(ty(m, "Color").decl.variants.len(), 2);
    assert_eq!(ty(m, "Speaker").kind(), TypeKind::Trait);
    assert_eq!(field_names(ty(m, "Point")), ["x", "y"]);
    assert_eq!(method_names(ty(m, "Animal")), ["speak"]);
    assert_eq!(method_names(ty(m, "Person")), ["helper"]);
    assert!(m.functions.iter().any(|f| f.2.name == "newDog"));
    assert!(rel(m, "Dog", "Animal", RelKind::Generalization));
    assert!(rel(m, "Dog", "Person", RelKind::Composition));
    assert!(rel(m, "Person", "Animal", RelKind::Composition));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn haskell_data_newtype_classes_and_instances() {
    let (pm, dir) = project(
        "hs",
        &[
            (
                "src/Shapes.hs",
                "module Shapes where\nimport Data.List (sort)\nimport Types\ndata Shape = Circle Double | Rect { w :: Double, h :: Double } deriving (Show)\nnewtype Wrapper a = Wrapper { unwrap :: a }\ndata Person = Person { name :: String, age :: Int, friends :: [Person], boss :: Maybe Person }\nclass Describable a where\n  describe :: a -> String\n  name' :: a -> String\ninstance Describable Shape where\n  describe (Circle _) = \"c\"\ntype Alias = [Shape]\n",
            ),
            (
                "src/Types.hs",
                "module Types where\ndata Config = Config { shape :: Shape, ids :: Set Id }\ndata Id = Id Int\n",
            ),
            ("dist-newstyle/x.hs", "data Junk = Junk\n"),
        ],
        "haskell",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "Alias",
            "Config",
            "Describable",
            "Id",
            "Person",
            "Shape",
            "Wrapper"
        ]
    );
    assert_eq!(ty(m, "Shape").kind(), TypeKind::Enum);
    assert_eq!(ty(m, "Shape").decl.variants.len(), 2);
    assert_eq!(ty(m, "Wrapper").decl.stereotype(), "newtype");
    assert_eq!(field_names(ty(m, "Wrapper")), ["unwrap"]);
    assert_eq!(
        field_names(ty(m, "Person")),
        ["name", "age", "friends", "boss"]
    );
    assert_eq!(ty(m, "Describable").decl.stereotype(), "typeclass");
    assert_eq!(ty(m, "Describable").decl.methods.len(), 2);
    assert!(
        rel(m, "Shape", "Describable", RelKind::Realization),
        "{:?}",
        m.relations
    );
    assert!(rel(m, "Person", "Person", RelKind::Composition));
    assert!(rel(m, "Config", "Shape", RelKind::Composition));
    assert!(rel(m, "Config", "Id", RelKind::Composition));
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with("::Shapes") && d.to.ends_with("::Types")),
        "{:?}",
        m.module_deps
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn ocaml_types_modules_signatures_and_classes() {
    let (pm, dir) = project(
        "ml",
        &[
            (
                "lib/shapes.ml",
                "open Geometry\n(* a comment with type fake = A | B *)\ntype shape = Circle of float | Rect of float * float\ntype point = { x : float; y : float; mutable tag : label }\ntype 'a tree = Leaf | Node of 'a tree * 'a * 'a tree\ntype label = string\nmodule type S = sig\n  type t\n  val create : unit -> t\n  val area : t -> float\nend\nmodule M : S = struct\n  type t = int\n  let create () = 0\n  let area x = 1.0\nend\nclass counter = object\n  val mutable n = 0\n  method incr = n <- n + 1\n  method private reset = n <- 0\nend\nclass sub = object\n  inherit counter\nend\nlet helper x y = x + y\n",
            ),
            ("_build/default/x.ml", "type junk = A\n"),
        ],
        "ocaml",
    );
    let m = &pm.model;
    assert_eq!(
        names(m),
        [
            "M", "M.t", "S", "counter", "label", "point", "shape", "sub", "tree"
        ]
        .map(String::from)
    );
    assert_eq!(ty(m, "shape").decl.variants.len(), 2);
    assert_eq!(ty(m, "shape").decl.variants[1].fields.len(), 2);
    assert_eq!(field_names(ty(m, "point")), ["x", "y", "tag"]);
    assert_eq!(ty(m, "tree").decl.variants.len(), 2);
    assert_eq!(ty(m, "S").decl.stereotype(), "module type");
    assert_eq!(ty(m, "S").decl.methods.len(), 2);
    assert_eq!(method_names(ty(m, "M")), ["area", "create"]);
    assert_eq!(method_names(ty(m, "counter")), ["incr", "reset"]);
    assert_eq!(field_names(ty(m, "counter")), ["n"]);
    assert!(rel(m, "sub", "counter", RelKind::Generalization));
    assert!(
        rel(m, "point", "label", RelKind::Composition)
            || ty(m, "point").decl.fields[2].ty == "label"
    );
    assert!(m.functions.iter().any(|f| f.2.name == "helper"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn rust_files_by_path_attribute_and_inline_modules_are_found() {
    let dir = std::env::temp_dir()
        .join(format!("symfx-{}-rust", std::process::id()))
        .join("proj");
    let _ = std::fs::remove_dir_all(&dir);
    let w = |p: &str, t: &str| {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, t).unwrap();
        path
    };
    let mut files = vec![
        w(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
        ),
        w("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        w(
            "crates/b/Cargo.toml",
            "[package]\nname = \"b-lib\"\n[lib]\npath = \"lib/root.rs\"\n",
        ),
        // `#[path]` to a file outside the crate's src, nested modules, `pub(crate)`, tuple/unit structs, generics, enums with data.
        w(
            "crates/a/src/lib.rs",
            "#[path = \"../../../shared/plug.rs\"]\npub mod plug;\npub mod inline {\n    pub mod deep {\n        pub struct Deep<T: Clone> { pub v: T }\n        pub(crate) struct Hidden;\n    }\n    pub mod file_mod;\n}\npub enum Op { Add(i32, i32), Neg { v: i32 }, Nop }\npub struct Pair(pub u8, pub u8);\n#[cfg(test)]\nmod tests { struct Skipped; }\nmod gen;\n",
        ),
        w(
            "crates/a/src/inline/file_mod.rs",
            "pub trait Tr { fn f(&self); }\npub struct Impl;\nimpl Tr for Impl { fn f(&self) {} }\n",
        ),
        w("crates/a/src/orphan.rs", "pub struct Orphan;\n"),
        w(
            "shared/plug.rs",
            "pub struct Plug { pub inner: crate::inline::deep::Deep<u8> }\n",
        ),
        w("crates/b/lib/root.rs", "pub struct FromB;\nmod sub;\n"),
        w(
            "crates/b/lib/sub.rs",
            "pub struct Sub { pub b: super::FromB }\n",
        ),
        w("target/debug/build/x.rs", "pub struct Built;\n"),
        w("vendor/dep/src/lib.rs", "pub struct Vendored;\n"),
        w("vendor/dep/Cargo.toml", "[package]\nname = \"dep\"\n"),
    ];
    files.push(w("crates/a/src/gen.rs", "pub struct Generated;\n"));
    let pm = ProjectModel::scan(&dir, Box::new(RustFrontend), &files);
    let m = &pm.model;
    let got = names(m);
    for want in [
        "Deep",
        "Hidden",
        "Op",
        "Pair",
        "Tr",
        "Impl",
        "Orphan",
        "Plug",
        "FromB",
        "Sub",
        "Generated",
    ] {
        assert!(got.contains(&want.to_string()), "missing {want} in {got:?}");
    }
    for no in ["Skipped", "Built", "Vendored"] {
        assert!(
            !got.contains(&no.to_string()),
            "{no} is not the project's: {got:?}"
        );
    }
    assert_eq!(
        ty(m, "Plug").module(),
        "a::plug",
        "the #[path] file is the module the declaration says"
    );
    assert_eq!(ty(m, "Deep").module(), "a::inline::deep");
    assert_eq!(ty(m, "Impl").module(), "a::inline::file_mod");
    assert_eq!(
        ty(m, "Sub").module(),
        "b_lib::sub",
        "a [lib] path crate and its modules"
    );
    assert_eq!(ty(m, "Hidden").decl.vis, Visibility::Crate);
    assert!(ty(m, "Pair").decl.tuple);
    assert_eq!(ty(m, "Deep").decl.generics.len(), 1);
    assert_eq!(ty(m, "Op").decl.variants.len(), 3);
    assert!(
        ty(m, "Impl")
            .impls
            .iter()
            .any(|i| i.trait_id.as_deref() == Some("a::inline::file_mod::Tr"))
    );
    assert!(rel(m, "Impl", "Tr", RelKind::Realization));
    assert!(
        rel(m, "Plug", "Deep", RelKind::Composition),
        "{:?}",
        m.relations
    );
    assert!(rel(m, "Sub", "FromB", RelKind::Composition));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn problem_files_are_counted_not_dropped() {
    let (pm, dir) = project(
        "bad",
        &[
            ("a.py", "class Fine:\n    x: int\n"),
            ("b.py", "class Broken(:\n    def (((\n"),
        ],
        "python",
    );
    assert!(pm.model.types.iter().any(|t| t.decl.name == "Fine"));
    assert_eq!(pm.problem_files().len(), 1);
    assert_eq!(pm.problem_summary(), "1 file could not be parsed cleanly");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn pickers_list_project_modules_and_a_big_project_narrows_by_crate_then_module() {
    let (pm, dir) = project(
        "pick",
        &[
            ("a/src/x.py", "class A1:\n    pass\nclass A2:\n    pass\n"),
            ("a/src/y.py", "class A3:\n    pass\n"),
            ("b/z.py", "class B1:\n    pass\n"),
            ("b/empty.py", "x = 1\n"),
            ("site-packages/dep.py", "class External:\n    pass\n"),
        ],
        "python",
    );
    let m = &pm.model;
    let all: Vec<String> = m
        .module_choices(None)
        .iter()
        .map(|c| c.label.clone())
        .collect();
    assert_eq!(
        all,
        [
            "pick::a::src::x  (2 types)",
            "pick::a::src::y  (1 type)",
            "pick::b::z  (1 type)"
        ],
        "no empty modules, no installed packages"
    );
    // The crate being edited first.
    let rust = ProjectModel::scan(&dir, Box::new(RustFrontend), &[]);
    assert!(rust.model.module_choices(None).is_empty());
    assert_eq!(m.types_under(None).len(), 4);
    assert_eq!(m.types_under(Some("pick::a")).len(), 3);
    assert_eq!(m.narrowing_choices(None), [("pick".to_string(), 4)]);
    assert_eq!(
        m.narrowing_choices(Some("pick")),
        [("pick::a".to_string(), 3), ("pick::b".to_string(), 1)]
    );
    assert_eq!(
        m.narrowing_choices(Some("pick::a::src")),
        [
            ("pick::a::src::x".to_string(), 2),
            ("pick::a::src::y".to_string(), 1)
        ]
    );
    assert!(in_scope("pick::a", "pick::a::src") && !in_scope("pick::a", "pick::ab"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
