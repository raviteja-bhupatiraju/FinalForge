//! Ground-truth tests of the Zig, Nim, Haskell, OCaml and JavaScript/TypeScript
//! frontends on complex fixtures, plus `dump_dir`, an ignored helper that prints a
//! project's model (`UML_DUMP=<dir> UML_LANG=<id> cargo test dump_dir -- --ignored --nocapture`).

use std::path::PathBuf;

use super::*;

fn walk(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            walk(&p, exts, out);
        } else if p
            .extension()
            .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
        {
            out.push(p);
        }
    }
}

pub(super) fn load_dir(dir: &Path, lang: &str) -> ProjectModel {
    let def = langs::defs().iter().find(|d| d.id == lang).unwrap();
    let mut files = Vec::new();
    walk(dir, def.extensions, &mut files);
    let fe = symbols::frontend(lang).unwrap();
    ProjectModel::scan(dir, fe, &files)
}

pub(super) fn describe(m: &Model) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for t in &m.types {
        let d = &t.decl;
        let _ = writeln!(
            s,
            "{} <<{}>> {}{}{}{}",
            t.id,
            d.stereotype(),
            d.vis.mark(),
            if d.generics.is_empty() {
                String::new()
            } else {
                format!(" <{}>", d.generics.join(","))
            },
            if d.supertraits.is_empty() {
                String::new()
            } else {
                format!(" extends {}", d.supertraits.join(","))
            },
            d.alias_of
                .as_ref()
                .map(|a| format!(" = {a}"))
                .unwrap_or_default(),
        );
        for f in &d.fields {
            let _ = writeln!(s, "    {}{}: {}", f.vis.mark(), f.name, f.ty);
        }
        for v in &d.variants {
            let _ = writeln!(
                s,
                "    | {}({})",
                v.name,
                v.fields
                    .iter()
                    .map(|f| format!("{}:{}", f.name, f.ty))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for x in &d.methods {
            let _ = writeln!(
                s,
                "    {}{}{}",
                x.vis.mark(),
                if x.is_static() { "static " } else { "" },
                x.uml()
            );
        }
        for (x, _) in &t.methods {
            let _ = writeln!(
                s,
                "    {}{}{}",
                x.vis.mark(),
                if x.is_static() { "static " } else { "" },
                x.uml()
            );
        }
        for i in &t.impls {
            let _ = writeln!(s, "    impl {} ({:?})", i.trait_ty, i.trait_id);
        }
    }
    for r in &m.relations {
        let _ = writeln!(
            s,
            "REL {:?} {} -> {} [{}] {}",
            r.kind,
            r.from,
            r.to,
            r.role.clone().unwrap_or_default(),
            r.multiplicity.clone().unwrap_or_default()
        );
    }
    for (module, _, f) in &m.functions {
        let _ = writeln!(s, "FN {module}::{}", f.uml());
    }
    for d in &m.module_deps {
        let _ = writeln!(
            s,
            "DEP {} -> {} x{}{}",
            d.from,
            d.to,
            d.count,
            if d.in_cycle { " CYCLE" } else { "" }
        );
    }
    s
}

#[test]
#[ignore = "tool: prints the model of a folder (UML_DUMP, UML_LANG)"]
fn dump_dir() {
    let dir = std::env::var("UML_DUMP").expect("UML_DUMP");
    let lang = std::env::var("UML_LANG").expect("UML_LANG");
    let t = std::time::Instant::now();
    let pm = load_dir(Path::new(&dir), &lang);
    eprintln!("{}\nscan: {:?}", describe(&pm.model), t.elapsed());
}

/// `UML_SEXP=<file> UML_LANG=haskell|zig|nim|javascript`: the grammar's tree of a file.
#[test]
#[ignore = "tool: prints the grammar tree of a file (UML_SEXP, UML_LANG)"]
fn dump_sexp() {
    use ccl::extra::CodeLanguage as L;
    let f = std::env::var("UML_SEXP").expect("UML_SEXP");
    let cl = match std::env::var("UML_LANG").unwrap().as_str() {
        "haskell" => L::Haskell,
        "zig" => L::Zig,
        "nim" => L::Nim,
        "typescript" => L::TypeScript,
        _ => L::JavaScript,
    };
    let src = std::fs::read_to_string(f).unwrap();
    eprintln!("{}", langs::dump(cl, &src));
}

// ---- ground truth ------------------------------------------------------------------------------------

fn project(name: &str, files: &[(&str, &str)], lang: &str) -> (ProjectModel, PathBuf) {
    let dir = std::env::temp_dir()
        .join(format!("umltruth-{}-{name}", std::process::id()))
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

fn done(dir: PathBuf) {
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// One type as the diagram shows it, without its module path: header, members, variants, impls.
fn brief(m: &Model, name: &str) -> String {
    use std::fmt::Write;
    let t = m.find_by_name(name).into_iter().next().unwrap_or_else(|| {
        panic!(
            "no type {name}; have {:?}",
            m.types
                .iter()
                .map(|t| t.decl.name.clone())
                .collect::<Vec<_>>()
        )
    });
    let d = &t.decl;
    let mut s = format!("{} <<{}>> {}", d.name, d.stereotype(), d.vis.mark());
    if !d.generics.is_empty() {
        let _ = write!(s, " <{}>", d.generics.join(", "));
    }
    if !d.supertraits.is_empty() {
        let _ = write!(s, " extends {}", d.supertraits.join(", "));
    }
    if let Some(a) = &d.alias_of {
        let _ = write!(s, " = {a}");
    }
    if !d.uses.is_empty() && d.alias_of.is_none() {
        let _ = write!(s, " uses {}", d.uses.join(", "));
    }
    if !d.derives.is_empty() {
        let _ = write!(s, " derives {}", d.derives.join(", "));
    }
    for f in &d.fields {
        let _ = write!(s, "\n  {}{}: {}", f.vis.mark(), f.name, f.ty);
    }
    for v in &d.variants {
        let args: Vec<String> = v
            .fields
            .iter()
            .map(|f| {
                if v.tuple {
                    f.ty.clone()
                } else {
                    format!("{}: {}", f.name, f.ty)
                }
            })
            .collect();
        let _ = write!(
            s,
            "\n  | {}{}{}",
            v.name,
            v.discriminant
                .as_ref()
                .map(|x| format!(" = {x}"))
                .unwrap_or_default(),
            if args.is_empty() {
                String::new()
            } else {
                format!("({})", args.join(", "))
            }
        );
    }
    for a in &d.assoc_types {
        let _ = write!(s, "\n  type {a}");
    }
    let methods = d.methods.iter().chain(t.methods.iter().map(|(m, _)| m));
    for x in methods {
        let _ = write!(
            s,
            "\n  {}{}{}{}",
            x.vis.mark(),
            if x.is_static() { "static " } else { "" },
            if x.is_abstract { "abstract " } else { "" },
            x.uml()
        );
    }
    for i in &t.impls {
        let _ = write!(s, "\n  impl {}", i.trait_ty);
    }
    s
}

fn rels(m: &Model) -> Vec<String> {
    let short = |id: &str| id.rsplit("::").next().unwrap_or(id).to_string();
    let mut v: Vec<String> = m
        .relations
        .iter()
        .map(|r| {
            format!(
                "{:?} {} -> {}{}{}",
                r.kind,
                short(&r.from),
                short(&r.to),
                r.role
                    .as_ref()
                    .map(|x| format!(" [{x}]"))
                    .unwrap_or_default(),
                r.multiplicity
                    .as_ref()
                    .filter(|x| *x != "1")
                    .map(|x| format!(" {x}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

fn type_names(m: &Model) -> Vec<String> {
    let mut v: Vec<String> = m.types.iter().map(|t| t.decl.name.clone()).collect();
    v.sort();
    v
}

/// Asserts the types of the model are exactly `expected` (any order).
fn assert_types(m: &Model, expected: &[&str]) {
    let mut e: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
    e.sort();
    assert_eq!(type_names(m), e);
}

fn has_rel(m: &Model, line: &str) {
    let all = rels(m);
    assert!(
        all.iter().any(|r| r == line),
        "missing relation `{line}` in:\n{}",
        all.join("\n")
    );
}

fn no_rel(m: &Model, line: &str) {
    let all = rels(m);
    assert!(
        !all.iter().any(|r| r == line),
        "unexpected relation `{line}` in:\n{}",
        all.join("\n")
    );
}

#[test]
fn haskell_multi_module_classes_gadts_exports_and_instances() {
    let (pm, dir) = project(
        "hsfix",
        &[
            (
                "src/Shapes/Types.hs",
                "{-# LANGUAGE GADTs #-}\n{-# LANGUAGE TypeFamilies #-}\nmodule Shapes.Types\n  ( Shape (..)\n  , Solid (..)\n  , Point (..)\n  , Person\n  , Expr (..)\n  , Pt\n  , Elem\n  , Wrapper (..)\n  ) where\n\nimport qualified Data.Map as M\n\n-- | Anything with an area.\nclass (Eq a, Show a) => Shape a where\n  area :: a -> Double\n  scale :: Double -> a -> a\n  describe :: a -> String\n  describe s = show s\n\nclass Shape a => Solid a where\n  volume :: a -> Double\n\ndata Point = Point { px :: !Double, py :: Double } deriving (Show, Eq)\n\ndata Circle = Circle\n  { center :: Point\n  , radius :: Double\n  , tags :: [String]\n  , owner :: Maybe Person\n  , byName :: M.Map String Point\n  , hook :: Int -> IO ()\n  }\n\nnewtype Wrapper a = Wrapper { unwrap :: a }\n\ndata Person = Person String Int | Anonymous\n\ntype Pt = (Double, Double)\n\ndata Expr a where\n  IntE :: Int -> Expr Int\n  Add :: Expr Int -> Expr Int -> Expr Int\n  If :: Expr Bool -> Expr a -> Expr a -> Expr a\n\ntype family Elem c\n\ninstance Shape Circle where\n  area c = radius c\n  scale k c = c\ninstance Solid Circle where\n  volume _ = 0\ninstance Show a => Show (Wrapper a) where\n  show _ = \"\"\n",
            ),
            (
                "app/Main.hs",
                "module Main (main) where\n\nimport Shapes.Types\n\ndata Config = Config { verbose :: Bool, shape :: Circle }\n\nmain :: IO ()\nmain = return ()\n",
            ),
        ],
        "haskell",
    );
    let m = &pm.model;
    assert_types(
        m,
        &[
            "Shape", "Solid", "Point", "Circle", "Wrapper", "Person", "Pt", "Expr", "Elem",
            "Config",
        ],
    );
    // Modules follow the headers, not the cabal source folders.
    assert_eq!(
        m.find_by_name("Shape")[0].decl.module,
        "hsfix::Shapes::Types"
    );
    assert_eq!(m.find_by_name("Config")[0].decl.module, "hsfix::app::Main");
    assert_eq!(
        brief(m, "Shape"),
        "Shape <<typeclass>> + <a> extends Eq, Show\n  +abstract area(a0: a): Double\n  +abstract scale(a0: Double, a1: a): a\n  +describe(a0: a): String"
    );
    assert_eq!(
        brief(m, "Solid"),
        "Solid <<typeclass>> + <a> extends Shape\n  +abstract volume(a0: a): Double"
    );
    assert_eq!(
        brief(m, "Point"),
        "Point <<data>> + derives Show, Eq\n  +px: Double\n  +py: Double"
    );
    // `Circle` is not exported: every mark is private.
    assert_eq!(
        brief(m, "Circle"),
        "Circle <<data>> -\n  -center: Point\n  -radius: Double\n  -tags: Vec<String>\n  -owner: Option<Person>\n  -byName: HashMap<String, Point>\n  -hook: fn(Int) -> IO<()>\n  impl Shape\n  impl Solid"
    );
    assert_eq!(
        brief(m, "Wrapper"),
        "Wrapper <<newtype>> + <a>\n  +unwrap: a\n  impl Show"
    );
    // Exported without its constructors: still an enum of two constructors.
    assert_eq!(
        brief(m, "Person"),
        "Person <<data>> +\n  | Person(String, Int)\n  | Anonymous"
    );
    assert_eq!(brief(m, "Pt"), "Pt <<type>> + = (Double, Double)");
    assert_eq!(
        brief(m, "Expr"),
        "Expr <<data>> + <a>\n  | IntE(Int)\n  | Add(Expr<Int>, Expr<Int>)\n  | If(Expr<Bool>, Expr<a>, Expr<a>)"
    );
    assert_eq!(brief(m, "Elem"), "Elem <<type family>> + <c>");
    assert_eq!(
        brief(m, "Config"),
        "Config <<data>> -\n  -verbose: Bool\n  -shape: Circle"
    );
    has_rel(m, "Generalization Solid -> Shape");
    has_rel(m, "Realization Circle -> Shape");
    has_rel(m, "Realization Circle -> Solid");
    has_rel(m, "Composition Circle -> Point [center]");
    has_rel(m, "Composition Circle -> Person [owner] 0..1");
    has_rel(m, "Composition Circle -> Point [byName] *");
    has_rel(m, "Composition Expr -> Expr [Add.0]");
    has_rel(m, "Composition Config -> Circle [shape]");
    no_rel(m, "Composition Circle -> Circle [hook]");
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from == "hsfix::app::Main" && d.to == "hsfix::Shapes::Types"),
        "{:?}",
        m.module_deps
    );
    done(dir);
}

#[test]
fn zig_generic_types_error_sets_unions_and_imports() {
    let (pm, dir) = project(
        "zigfix",
        &[
            (
                "src/main.zig",
                "const std = @import(\"std\");\nconst geo = @import(\"geo.zig\");\nconst Vec2 = geo.Vec2;\n\npub const Shape = union(enum) {\n    circle: f32,\n    rect: struct { w: f32, h: f32 },\n    none,\n    pub fn area(self: Shape) f32 {\n        _ = self;\n        return 0;\n    }\n};\npub const Level = enum(u8) { low = 1, mid = 5, high, _ };\npub const ParseError = error{ Eof, BadToken };\nconst Handle = opaque {};\npub const Flags = packed struct(u8) { a: bool, b: bool, _pad: u6 = 0 };\n\npub fn Stack(comptime T: type) type {\n    return struct {\n        items: []T,\n        top: usize = 0,\n        const Self = @This();\n        pub fn push(self: *Self, v: T) !void {}\n        pub fn peek(self: *const Self) ?T {}\n        pub fn init() Self {}\n    };\n}\npub const IntStack = Stack(i32);\n\npub const World = struct {\n    allocator: std.mem.Allocator,\n    shapes: std.ArrayList(Shape),\n    index: std.StringHashMap(*Entity),\n    origin: Vec2,\n    grid: [4]Vec2,\n    level: Level = .low,\n    next: ?*World = null,\n    stack: Stack(Entity),\n    const Self = @This();\n    pub fn init(allocator: std.mem.Allocator) World {}\n    pub fn add(self: *World, s: Shape) ParseError!void {}\n    fn hidden(self: Self) void {}\n    pub const Kind = enum { a, b };\n};\npub const Entity = struct { id: u32, pos: Vec2 };\n",
            ),
            (
                "src/geo.zig",
                "pub const Vec2 = struct {\n    x: f32 = 0,\n    y: f32 = 0,\n    pub fn len(self: Vec2) f32 {}\n    pub fn zero() Vec2 {}\n};\n",
            ),
        ],
        "zig",
    );
    let m = &pm.model;
    assert_types(
        m,
        &[
            "Shape",
            "Level",
            "ParseError",
            "Handle",
            "Flags",
            "Stack",
            "IntStack",
            "World",
            "Kind",
            "Entity",
            "Vec2",
        ],
    );
    assert_eq!(
        brief(m, "Shape"),
        "Shape <<union(enum)>> +\n  +circle: f32\n  +rect: struct { w: f32, h: f32 }\n  +none: void\n  +area(): f32"
    );
    assert_eq!(
        brief(m, "Level"),
        "Level <<enum(u8)>> +\n  | low = 1\n  | mid = 5\n  | high\n  | _"
    );
    assert_eq!(
        brief(m, "ParseError"),
        "ParseError <<error set>> +\n  | Eof\n  | BadToken"
    );
    assert_eq!(brief(m, "Handle"), "Handle <<opaque>> -");
    assert_eq!(
        brief(m, "Flags"),
        "Flags <<packed struct(u8)>> +\n  +a: bool\n  +b: bool\n  +_pad: u6"
    );
    assert_eq!(
        brief(m, "Stack"),
        "Stack <<struct>> + <T>\n  +items: Vec<T>\n  +top: usize\n  +push(v: T)\n  +peek(): Option<T>\n  +static init(): Self"
    );
    assert_eq!(brief(m, "IntStack"), "IntStack <<type>> + = Stack<i32>");
    assert_eq!(
        brief(m, "World"),
        "World <<struct>> +\n  +allocator: Allocator\n  +shapes: Vec<Shape>\n  +index: HashMap<String, &Entity>\n  +origin: Vec2\n  +grid: [Vec2; 4]\n  +level: Level\n  +next: Option<&World>\n  +stack: Stack<Entity>\n  +static init(allocator: Allocator): World\n  +add(s: Shape): Result<void, ParseError>\n  -hidden()"
    );
    assert_eq!(brief(m, "Kind"), "Kind <<enum>> +\n  | a\n  | b");
    assert_eq!(
        brief(m, "Vec2"),
        "Vec2 <<struct>> +\n  +x: f32\n  +y: f32\n  +len(): f32\n  +static zero(): Vec2"
    );
    has_rel(m, "Composition World -> Vec2 [origin]");
    has_rel(m, "Composition World -> Vec2 [grid] 4");
    has_rel(m, "Composition World -> Shape [shapes] *");
    has_rel(m, "Association World -> Entity [index] *");
    has_rel(m, "Association World -> World [next] 0..1");
    has_rel(m, "Composition World -> Level [level]");
    has_rel(m, "Composition World -> Stack [stack]");
    has_rel(m, "Composition Entity -> Vec2 [pos]");
    has_rel(m, "Dependency World -> ParseError");
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from == "zigfix::src::main" && d.to == "zigfix::src::geo"),
        "{:?}",
        m.module_deps
    );
    done(dir);
}

#[test]
fn nim_objects_variants_enums_generics_and_methods() {
    let (pm, dir) = project(
        "nimfix",
        &[
            (
                "src/shapes.nim",
                "import std/[tables, strutils]\nimport ./geometry\n\ntype\n  ShapeKind* = enum\n    skCircle = \"circle\", skRect, skPoly = 5\n  Shape* = ref object of RootObj\n    name*: string\n    origin: Point\n    tags: seq[string]\n    cache: Table[string, Shape]\n  Circle* = ref object of Shape\n    radius*: float\n  Node = object\n    case kind: ShapeKind\n    of skCircle: r: float\n    of skRect:\n      w, h: float\n    else: discard\n    next: ref Node\n  Pair = tuple[a: Shape, b: int]\n  Id = distinct int\n  Stack*[T] = object\n    items: seq[T]\n  Comparable = concept x, y\n    x < y\n  Visitor = proc (s: Shape): bool\n  Grid = array[4, Shape]\n\nmethod area*(s: Shape): float {.base.} = 0.0\nmethod area*(c: Circle): float = 3.14 * c.radius\nproc push*[T](s: var Stack[T], x: T) = discard\nfunc size(s: Stack): int = 0\nproc newCircle*(r: float): Circle = Circle(radius: r)\nproc `$`*(s: Shape): string = s.name\n",
            ),
            (
                "src/geometry.nim",
                "type Point* = object\n  x*, y*: float\n",
            ),
        ],
        "nim",
    );
    let m = &pm.model;
    assert_types(
        m,
        &[
            "ShapeKind",
            "Shape",
            "Circle",
            "Node",
            "Pair",
            "Id",
            "Stack",
            "Comparable",
            "Visitor",
            "Grid",
            "Point",
        ],
    );
    assert_eq!(
        brief(m, "ShapeKind"),
        "ShapeKind <<enum>> +\n  | skCircle = \"circle\"\n  | skRect\n  | skPoly = 5"
    );
    assert_eq!(
        brief(m, "Shape"),
        "Shape <<ref object>> +\n  +name: string\n  -origin: Point\n  -tags: Vec<string>\n  -cache: HashMap<string, Shape>\n  +area(): float\n  +$(): string"
    );
    assert_eq!(
        brief(m, "Circle"),
        "Circle <<ref object>> + extends Shape\n  +radius: float\n  +area(): float"
    );
    assert_eq!(
        brief(m, "Node"),
        "Node <<object>> -\n  -kind: ShapeKind\n  -r: float\n  -w: float\n  -h: float\n  -next: &Node"
    );
    assert_eq!(brief(m, "Pair"), "Pair <<tuple>> -\n  -a: Shape\n  -b: int");
    assert_eq!(brief(m, "Id"), "Id <<distinct>> - = int");
    assert_eq!(
        brief(m, "Stack"),
        "Stack <<object>> + <T>\n  -items: Vec<T>\n  +push(x: T)\n  -size(): int"
    );
    assert_eq!(brief(m, "Comparable"), "Comparable <<concept>> -");
    assert_eq!(
        brief(m, "Visitor"),
        "Visitor <<type>> - = fn(Shape) -> bool"
    );
    assert_eq!(brief(m, "Grid"), "Grid <<type>> - = [Shape; 4]");
    has_rel(m, "Generalization Circle -> Shape");
    has_rel(m, "Composition Shape -> Point [origin]");
    has_rel(m, "Composition Shape -> Shape [cache] *");
    has_rel(m, "Composition Node -> ShapeKind [kind]");
    has_rel(m, "Association Node -> Node [next]");
    has_rel(m, "Composition Pair -> Shape [a]");
    assert!(
        m.functions
            .iter()
            .any(|f| f.2.name == "newCircle" && f.2.ret.as_deref() == Some("Circle"))
    );
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from == "nimfix::src::shapes" && d.to == "nimfix::src::geometry"),
        "{:?}",
        m.module_deps
    );
    done(dir);
}

#[test]
fn ocaml_records_variants_modules_functors_and_classes() {
    let (pm, dir) = project(
        "mlfix",
        &[
            (
                "lib/shapes.ml",
                "(* a comment with type fake = A | B and \"a string\" *)\nopen Geometry\n\ntype point = { x : float; y : float; mutable label : string option }\ntype shape =\n  | Circle of point * float\n  | Rect of { corner : point; w : float; h : float }\n  | Group of shape list\ntype 'a tree = Leaf | Node of 'a tree * 'a * 'a tree\ntype scene = (string, shape) Hashtbl.t\ntype handler = point -> unit\n\nmodule type ORDERED = sig\n  type t\n  val compare : t -> t -> int\n  val show : t -> string\nend\n\nmodule Heap (O : ORDERED) : sig\n  type t\n  val empty : t\n  val push : O.t -> t -> t\nend = struct\n  type t = E | T of int * O.t * t * t\n  let empty = E\n  let push x h = T (1, x, h, E)\nend\n\nmodule Int_ord : ORDERED = struct\n  type t = int\n  let compare a b = Stdlib.compare a b\n  let show = string_of_int\nend\n\nmodule Int_heap = Heap (Int_ord)\n\nclass virtual drawable = object\n  val mutable visible = true\n  method virtual draw : point -> unit\n  method private hide = visible <- false\nend\n\nclass circle (r : float) = object\n  inherit drawable\n  val radius : float = r\n  method draw p = ()\n  method area : float = 3.14\nend\n\nlet origin = { x = 0.; y = 0.; label = None }\nlet area s = match s with _ -> 0.0\nlet rec total (shapes : shape list) : float = List.fold_left (fun acc s -> acc +. area s) 0. shapes\n",
            ),
            ("lib/shapes.mli", "type point\nval area : point -> float\n"),
            ("lib/geometry.ml", "type vec = { dx : float; dy : float }\n"),
        ],
        "ocaml",
    );
    let m = &pm.model;
    assert_types(
        m,
        &[
            "point",
            "shape",
            "tree",
            "scene",
            "handler",
            "ORDERED",
            "Heap",
            "Heap.t",
            "Int_ord",
            "Int_ord.t",
            "Int_heap",
            "drawable",
            "circle",
            "vec",
        ],
    );
    assert_eq!(
        brief(m, "point"),
        "point <<record>> +\n  +x: float\n  +y: float\n  +label: Option<string>"
    );
    assert_eq!(
        brief(m, "shape"),
        "shape <<variant>> +\n  | Circle(point, float)\n  | Rect(corner: point, w: float, h: float)\n  | Group(Vec<shape>)"
    );
    assert_eq!(
        brief(m, "tree"),
        "tree <<variant>> + <'a>\n  | Leaf\n  | Node(tree<'a>, 'a, tree<'a>)"
    );
    assert_eq!(
        brief(m, "scene"),
        "scene <<type>> + = HashMap<string, shape>"
    );
    assert_eq!(
        brief(m, "handler"),
        "handler <<type>> + = fn(point) -> unit"
    );
    assert_eq!(
        brief(m, "ORDERED"),
        "ORDERED <<module type>> +\n  type t\n  +compare(a0: ORDERED.t, a1: ORDERED.t): int\n  +show(a0: ORDERED.t): string"
    );
    assert_eq!(
        brief(m, "Heap"),
        "Heap <<functor>> + <O : ORDERED> uses ORDERED\n  +empty: Heap.t\n  +push(a0: O.t, a1: Heap.t): Heap.t"
    );
    assert_eq!(
        brief(m, "Heap.t"),
        "Heap.t <<variant>> +\n  | E\n  | T(int, O.t, Heap.t, Heap.t)"
    );
    assert_eq!(
        brief(m, "Int_ord"),
        "Int_ord <<module>> +\n  +show: \n  +compare(a, b)\n  impl ORDERED"
    );
    assert_eq!(brief(m, "Int_ord.t"), "Int_ord.t <<type>> + = int");
    assert_eq!(
        brief(m, "Int_heap"),
        "Int_heap <<module>> + uses Heap, Int_ord"
    );
    assert_eq!(
        brief(m, "drawable"),
        "drawable <<class>> +\n  -visible: \n  +abstract draw(a0: point): unit\n  -hide()"
    );
    assert_eq!(
        brief(m, "circle"),
        "circle <<class>> + extends drawable\n  -radius: float\n  +draw(p)\n  +area(): float"
    );
    has_rel(m, "Composition shape -> point [Circle.0]");
    has_rel(m, "Composition shape -> shape [Group] *");
    has_rel(m, "Association scene -> shape");
    has_rel(m, "Realization Int_ord -> ORDERED");
    has_rel(m, "Generalization circle -> drawable");
    has_rel(m, "Association Heap -> ORDERED");
    has_rel(m, "Association Int_heap -> Heap");
    has_rel(m, "Association Int_heap -> Int_ord");
    has_rel(m, "Composition Heap.t -> Heap.t [T.2]");
    // The `.mli` declares the same names: one `area`, one `point` (the record).
    assert_eq!(m.functions.iter().filter(|f| f.2.name == "area").count(), 1);
    assert!(
        m.functions
            .iter()
            .any(|f| f.2.name == "total" && f.2.ret.as_deref() == Some("float"))
    );
    done(dir);
}

#[test]
fn typescript_classes_interfaces_enums_namespaces_and_imports() {
    let (pm, dir) = project(
        "tsfix",
        &[
            (
                "src/models/shape.ts",
                "import { Point } from \"./point\";\nimport type { Style } from \"../style\";\n\nexport interface Drawable {\n  draw(ctx: Canvas): void;\n  readonly id: string;\n  tags?: string[];\n}\nexport interface Resizable extends Drawable, Serializable {\n  resize(by: number): this;\n}\nexport interface Serializable { toJSON(): string }\n\nexport abstract class Shape<T extends Style = Style> implements Drawable, Serializable {\n  static count = 0;\n  readonly id: string = \"\";\n  #secret: number;\n  protected origin: Point;\n  private children: Shape[] = [];\n  lookup: Map<string, Shape> = new Map();\n  maybe: Point | null;\n  pair: [Point, Style];\n  constructor(public name: string, private readonly pos: Point, protected tag?: Style) {}\n  abstract area(): number;\n  draw(ctx: Canvas): void {}\n  toJSON() { return \"\"; }\n  get size(): number { return 0; }\n  static create(): Shape { return null as any; }\n  scale(by: number): void;\n  scale(by: string): void;\n  scale(by: any): void {}\n}\n\nexport class Circle extends Shape implements Resizable {\n  radius = 1;\n  area() { return 3.14 * this.radius ** 2; }\n  resize(by: number) { return this; }\n}\n\nexport enum Kind { Round = \"round\", Square = 1, Other }\nexport type Id = string | number;\nexport type Pt = { x: number; y: number; owner?: Shape };\nexport namespace Geo { export interface Box { w: number } }\n",
            ),
            (
                "src/models/point.ts",
                "export class Point {\n  constructor(public x: number, public y: number) {}\n  static origin = new Point(0, 0);\n  dist(other: Point): number { return 0; }\n}\n",
            ),
            ("src/style.ts", "export interface Style { color: string }\n"),
            (
                "src/legacy.js",
                "class Dog extends Shape {\n  #owner;\n  constructor(name, owner) { super(name); this.owner = new Point(1, 2); this.tricks = []; this.age = 3; }\n  bark() {}\n  static create() { return new Dog(\"x\"); }\n}\n",
            ),
        ],
        "javascript",
    );
    let m = &pm.model;
    assert_types(
        m,
        &[
            "Drawable",
            "Resizable",
            "Serializable",
            "Shape",
            "Circle",
            "Kind",
            "Id",
            "Pt",
            "Box",
            "Point",
            "Style",
            "Dog",
        ],
    );
    assert_eq!(
        brief(m, "Shape"),
        "Shape <<abstract class>> + <T extends Style = Style>\n  +count: number\n  +id: string\n  -secret: number\n  #origin: Point\n  -children: Vec<Shape>\n  +lookup: HashMap<string, Shape>\n  +maybe: Option<Point>\n  +pair: (Point, Style)\n  +name: string\n  -pos: Point\n  #tag: Option<Style>\n  +size: number\n  +constructor(name: string, pos: Point, tag: Style)\n  +abstract area(): number\n  +draw(ctx: Canvas): void\n  +toJSON()\n  +static create(): Shape\n  +scale(by: any): void\n  impl Drawable\n  impl Serializable"
    );
    assert_eq!(
        brief(m, "Circle"),
        "Circle <<class>> + extends Shape\n  +radius: number\n  +area()\n  +resize(by: number)\n  impl Resizable"
    );
    assert_eq!(
        brief(m, "Kind"),
        "Kind <<enum>> +\n  | Round = \"round\"\n  | Square = 1\n  | Other"
    );
    assert_eq!(
        brief(m, "Drawable"),
        "Drawable <<interface>> +\n  +id: string\n  +tags: Option<Vec<string>>\n  +abstract draw(ctx: Canvas): void"
    );
    assert_eq!(
        brief(m, "Resizable"),
        "Resizable <<interface>> + extends Drawable, Serializable\n  +abstract resize(by: number): this"
    );
    assert_eq!(
        brief(m, "Pt"),
        "Pt <<type>> +\n  +x: number\n  +y: number\n  +owner: Option<Shape>"
    );
    assert_eq!(
        brief(m, "Dog"),
        "Dog <<class>> + extends Shape\n  -owner: Point\n  +tricks: Array\n  +age: number\n  +constructor(name, owner)\n  +bark()\n  +static create()"
    );
    has_rel(m, "Generalization Circle -> Shape");
    has_rel(m, "Realization Circle -> Resizable");
    has_rel(m, "Realization Shape -> Drawable");
    has_rel(m, "Generalization Resizable -> Drawable");
    has_rel(m, "Composition Shape -> Point [pair]");
    has_rel(m, "Composition Shape -> Style [tag] 0..1");
    has_rel(m, "Composition Shape -> Shape [lookup] *");
    has_rel(m, "Composition Pt -> Shape [owner] 0..1");
    has_rel(m, "Composition Dog -> Point [owner]");
    done(dir);
}

/// Every frontend of mine reads truncated and mangled real sources without panicking.
#[test]
fn frontends_survive_truncated_sources() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    assert!(samples.is_dir(), "the repo's samples folder is missing");
    let mut checked = 0;
    for (lang, dir) in [
        ("haskell", "haskell"),
        ("ocaml", "ocaml"),
        ("zig", "polyglot/zig-app"),
        ("nim", "polyglot/nim-app"),
        ("javascript", "polyglot/showcase"),
    ] {
        let def = langs::defs().iter().find(|d| d.id == lang).unwrap();
        let mut files = Vec::new();
        walk(&samples.join(dir), def.extensions, &mut files);
        let fe = symbols::frontend(lang).unwrap();
        for f in files.iter().take(12) {
            let Ok(text) = std::fs::read_to_string(f) else {
                continue;
            };
            let sf = fe.source_files(f.parent().unwrap(), std::slice::from_ref(f));
            for cut in (0..=text.len()).step_by((text.len() / 9).max(1)) {
                let mut at = cut;
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                // The tail cut off, and the same text with its brackets mangled.
                let _ = fe.parse(&sf[0], &text[..at]);
                let mangled: String = text[..at]
                    .chars()
                    .map(|c| if c == ')' || c == '}' { ' ' } else { c })
                    .collect();
                let _ = fe.parse(&sf[0], &mangled);
                checked += 1;
            }
        }
    }
    assert!(checked > 50, "too few sources checked: {checked}");
}

/// A big file reads in a blink: thousands of declarations per language.
#[test]
fn thousands_of_declarations_per_language_are_all_read() {
    let n = 3000;
    let mut hs = String::from("module Big where\n");
    let mut zig = String::new();
    let mut nim = String::from("type\n");
    let mut ml = String::new();
    let mut ts = String::new();
    for i in 0..n {
        hs += &format!(
            "data T{i} = T{i} {{ a{i} :: Int, b{i} :: Maybe T{} }} deriving (Show)\n",
            (i + 1) % n
        );
        zig += &format!(
            "pub const T{i} = struct {{ a: u32, b: ?*T{}, pub fn f(self: T{i}) u32 {{ return 0; }} }};\n",
            (i + 1) % n
        );
        nim += &format!("  T{i} = ref object\n    a: int\n    b: T{}\n", (i + 1) % n);
        ml += &format!(
            "type t{i} = {{ a : int; b : t{} option }}\nlet f{i} x = x + {i}\n",
            (i + 1) % n
        );
        ts += &format!(
            "export class T{i} {{ a: number; b: T{}; m(x: T{i}): void {{}} }}\n",
            (i + 1) % n
        );
    }
    for (lang, file, text) in [
        ("haskell", "src/Big.hs", hs),
        ("zig", "src/big.zig", zig),
        ("nim", "src/big.nim", nim),
        ("ocaml", "lib/big.ml", ml),
        ("javascript", "src/big.ts", ts),
    ] {
        let t = std::time::Instant::now();
        let (pm, dir) = project("big", &[(file, &text)], lang);
        let took = t.elapsed();
        assert_eq!(
            pm.model.types.len(),
            n,
            "{lang}: {} types",
            pm.model.types.len()
        );
        assert!(took.as_secs_f64() < 15.0, "{lang} took {took:?}");
        done(dir);
    }
}
