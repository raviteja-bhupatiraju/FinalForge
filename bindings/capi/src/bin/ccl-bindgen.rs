//! ccl-bindgen: typed Nim, Zig and Go bindings from CCL's own reflection.
//!
//!   ccl-bindgen classes nim  > ccl_classes.nim   (a type per class, a
//!   ccl-bindgen classes zig  > ccl_classes.zig    getter/setter per
//!                                                 property, a proc per
//!                                                 method, onX per event,
//!                                                 a type per event
//!                                                 argument type, the
//!                                                 paint-time canvas)
//!   ccl-bindgen classes go  > classes.go         (bindings/go/ccl)
//!   ccl-bindgen classes python [A,B] > classes.py  (bindings/python/ccl: typed ctypes classes)
//!   ccl-bindgen classes ocaml DIR              (bindings/ocaml/ccl: a module per class, args.ml, canvas.ml, C stubs)
//!   ccl-bindgen classes haskell DIR           (bindings/haskell/Ccl: a module per class, Args, Canvas, Enums)
//!   ccl-bindgen classes craw > charts.craw       (Craw `component`s of the packages' classes)
//!   ccl-bindgen form zig unit1.rfm > unit1_form.zig   (a form's components)
//!
//! What the IDE runs when it builds a Nim or Zig project's CCL runtime: the
//! classes of the project's component packages (compiled into the runtime,
//! registered by `ccl_register_packages`) get types like CCL's own.

use ccl_core::App;
use ccl_core::component::{Component, ComponentId};
use ccl_core::methods::{ArgKind, DynHandler};
use ccl_core::reflect::PropKind;

const CLASSES: &str = include_str!("../../classes.txt");

// rust-studio: packages (a project's runtime replaces this function)
/// Registers the classes of the component packages compiled into this
/// runtime (none in CCL's own bindings).
fn register_packages(_classes: &mut ccl_core::component::ClassRegistry) {}
// rust-studio: end packages

fn classes() -> Vec<&'static str> {
    CLASSES
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next())
        .collect()
}

struct MethodSig {
    name: &'static str,
    params: Vec<(&'static str, ArgKind)>,
    ret: ArgKind,
}

struct ClassInfo {
    name: String,
    /// A class of a component package (registered by `ccl_register_packages`).
    package: bool,
    props: Vec<(String, PropKind)>,
    /// (event, argument type, paint-time)
    events: Vec<(String, &'static str, bool)>,
    methods: Vec<MethodSig>,
    /// The identifiers of each enumeration property (`Align` -> `alNone`, ...), when the class says.
    enums: Vec<(String, Vec<String>)>,
}

fn class_info(app: &App, name: &str) -> Option<ClassInfo> {
    let c: Box<dyn Component> = app.classes.construct(name)?;
    let mut props = Vec::new();
    let mut events = Vec::new();
    let mut enums = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let probe = DynHandler::event(|_, _, _| {});
    for p in c.prop_list() {
        if !seen.insert(p.name.to_ascii_lowercase()) {
            continue;
        }
        if p.kind == PropKind::Event {
            if let Some(b) = c.event_binding(p.name, &probe) {
                events.push((p.name.to_string(), b.args_type, b.paint));
            }
        } else {
            if p.kind == PropKind::Ident
                && let Some(v) = c.enum_values(p.name)
            {
                enums.push((
                    p.name.to_string(),
                    v.iter().map(|x| x.to_string()).collect(),
                ));
            }
            props.push((p.name.to_string(), p.kind));
        }
    }
    let methods = ccl_core::methods::methods_of(&*c)
        .all()
        .into_iter()
        .map(|m| MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        })
        .collect();
    Some(ClassInfo {
        name: name.to_string(),
        package: false,
        props,
        events,
        methods,
        enums,
    })
}

/// `Caption` -> `caption`, `OnClick` -> `onClick`, `HTMLText` -> `htmlText`.
fn camel(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() && chars[i].is_ascii_uppercase() {
        // keep the last capital of a run if a lowercase follows (HTMLText)
        if i > 0 && i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase() {
            break;
        }
        out.push(chars[i].to_ascii_lowercase());
        i += 1;
    }
    out.extend(&chars[i..]);
    out
}

/// `can_close` -> `canClose`, `node_` -> `node`.
fn snake_to_camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for ch in name.trim_end_matches('_').chars() {
        if ch == '_' {
            up = true;
        } else if up {
            out.push(ch.to_ascii_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    out
}

enum Ty {
    Bool,
    Int,
    Float,
    Text,
}

fn ty_of(k: PropKind) -> Option<Ty> {
    Some(match k {
        PropKind::Bool => Ty::Bool,
        PropKind::Int => Ty::Int,
        PropKind::Float => Ty::Float,
        PropKind::Str
        | PropKind::Ident
        | PropKind::Set
        | PropKind::Color
        | PropKind::ShortCut
        | PropKind::Ref
        | PropKind::Strings => Ty::Text,
        _ => return None,
    })
}

/// The binding's name of an argument type (`TreeNodeArgs`; `String` ->
/// `StringArgs`); `None` for `()`.
fn args_name(ty: &str) -> Option<String> {
    Some(match ty {
        "()" => return None,
        "usize" => "IndexArgs".into(),
        "ComponentId" => "ComponentArgs".into(),
        t if t.ends_with("Args") => t.to_string(),
        t => format!("{t}Args"),
    })
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Nim
// ---------------------------------------------------------------------------

const NIM_KEYWORDS: &[&str] = &[
    "addr",
    "and",
    "as",
    "asm",
    "bind",
    "block",
    "break",
    "case",
    "cast",
    "concept",
    "const",
    "continue",
    "converter",
    "defer",
    "discard",
    "distinct",
    "div",
    "do",
    "elif",
    "else",
    "end",
    "enum",
    "except",
    "export",
    "finally",
    "for",
    "from",
    "func",
    "if",
    "import",
    "in",
    "include",
    "interface",
    "is",
    "isnot",
    "iterator",
    "let",
    "macro",
    "method",
    "mixin",
    "mod",
    "nil",
    "not",
    "notin",
    "object",
    "of",
    "or",
    "out",
    "proc",
    "ptr",
    "raise",
    "ref",
    "return",
    "shl",
    "shr",
    "static",
    "template",
    "try",
    "tuple",
    "type",
    "using",
    "var",
    "when",
    "while",
    "xor",
    "yield",
];

/// A parameter or field name for Nim (keywords get a `V`).
fn nim_param(name: &str) -> String {
    let c = snake_to_camel(name);
    if NIM_KEYWORDS.contains(&c.as_str()) {
        format!("{c}V")
    } else {
        c
    }
}

fn nim_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "void",
        ArgKind::Bool => "bool",
        ArgKind::Int => "int",
        ArgKind::Float => "float",
        ArgKind::Str => "string",
        ArgKind::Color => "int",
        ArgKind::Ref => "Component",
        ArgKind::List => "seq[string]",
        ArgKind::Rect => "Rect",
        ArgKind::Point => "Point",
    }
}

/// The parameter type (lists come in as open arrays).
fn nim_param_type(k: ArgKind) -> &'static str {
    if k == ArgKind::List {
        "openArray[string]"
    } else {
        nim_type(k)
    }
}

/// Code before the call (a list's joined text) and the `CclValue` of
/// parameter `p` (i-th).
fn nim_value(p: &str, k: ArgKind, i: usize, pre: &mut String) -> String {
    match k {
        ArgKind::Color => format!("rvColor({p})"),
        ArgKind::List => {
            *pre += &format!("  let l{i} = joinLines({p})\n");
            format!("rvList(l{i})")
        }
        _ => format!("rv({p})"),
    }
}

fn nim_result(k: ArgKind, raw: &str) -> String {
    match k {
        ArgKind::Nil => String::new(),
        ArgKind::Bool => "r.toBool".into(),
        ArgKind::Int => "r.toInt".into(),
        ArgKind::Float => "r.toFloat".into(),
        ArgKind::Str => "r.toStr".into(),
        ArgKind::Color => "r.toColor".into(),
        ArgKind::Ref => format!("r.toComponent({raw})"),
        ArgKind::List => "r.toList".into(),
        ArgKind::Rect => "r.toRect".into(),
        ArgKind::Point => "r.toPoint".into(),
    }
}

/// A proc calling method `m` of `recv` (a class, or `Canvas`).
fn nim_method(recv: &str, m: &MethodSig, raw: &str) -> String {
    let mut params = format!("c: {recv}");
    let mut pre = String::new();
    let mut vals = Vec::new();
    for (i, (p, k)) in m.params.iter().enumerate() {
        let pn = nim_param(p);
        params += &format!("; {pn}: {}", nim_param_type(*k));
        vals.push(nim_value(&pn, *k, i, &mut pre));
    }
    let args = if vals.is_empty() {
        String::new()
    } else {
        format!(", {}", vals.join(", "))
    };
    let call = format!("c.callMethod(\"{}\"{args})", m.name);
    let id = camel(m.name);
    if m.ret == ArgKind::Nil {
        format!("proc `{id}`*({params}) =\n{pre}  discard {call}\n")
    } else {
        format!(
            "proc `{id}`*({params}): {} {{.discardable.}} =\n{pre}  let r = {call}\n  {}\n",
            nim_type(m.ret),
            nim_result(m.ret, raw)
        )
    }
}

/// The bindings' name of an event's argument type when they declare it
/// (a package's own argument types are not: its events get `EventArgs`).
fn declared_args(ty: &str) -> Option<String> {
    let n = args_name(ty)?;
    ccl_core::methods::args_types()
        .iter()
        .any(|(t, _)| *t == ty)
        .then_some(n)
}

fn nim(infos: &[ClassInfo]) -> String {
    let mut s = String::from(
        "## Generated by ccl-bindgen from CCL's reflection: do not edit.\n## A type per class (typed properties, methods, `onX=` per event), a type\n## per event argument type, and the paint-time canvas.\n\nimport ccl\n\ntype\n",
    );
    for c in infos {
        s += &format!("  {}* = object of Component\n", c.name);
    }
    // Event argument types.
    let all_args = ccl_core::methods::args_types();
    for (ty, _) in &all_args {
        if let Some(n) = args_name(ty) {
            s += &format!("  {n}* = object of EventArgs\n    ## `{ty}`.\n");
        }
    }
    s += "\n# ---- event arguments\n";
    for (ty, fields) in &all_args {
        let Some(n) = args_name(ty) else { continue };
        for (f, k) in fields.iter() {
            let id = nim_param(f);
            let mut pre = String::new();
            let val = nim_value("v", *k, 0, &mut pre);
            let r = nim_result(*k, "a.raw.cast[ptr CclAppRaw]");
            if *k == ArgKind::Ref {
                // A field's component: its id (the app is the handler's).
                s += &format!(
                    "proc `{id}`*(a: {n}): CclId =\n  cast[CclId](a.getField(\"{f}\").i)\n"
                );
                s += &format!("proc `{id}=`*(a: {n}; v: Component) = a.setField(\"{f}\", rv(v))\n");
                continue;
            }
            s += &format!(
                "proc `{id}`*(a: {n}): {} =\n  let r = a.getField(\"{f}\")\n  {r}\n",
                nim_type(*k)
            );
            s += &format!(
                "proc `{id}=`*(a: {n}; v: {}) =\n{pre}  a.setField(\"{f}\", {val})\n",
                nim_param_type(*k)
            );
        }
    }
    // The events' argument types, for `cclForm` (compile time only).
    s += "\n# (class, event, argument type) of every event that has arguments.\nconst cclEventArgs* = [\n";
    for c in infos {
        for (e, ty, _) in &c.events {
            if let Some(n) = declared_args(ty) {
                s += &format!("  (\"{}\", \"{e}\", \"{n}\"),\n", c.name);
            }
        }
    }
    s += "]\n\n# ---- the canvas of paint-time events (args.canvas)\n";
    for m in ccl_core::methods::CANVAS {
        let sig = MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        };
        s += &nim_method("Canvas", &sig, "nil");
    }
    if infos.iter().any(|c| c.package) {
        s += "\n# ---- the project's component packages\nproc ccl_register_packages(app: ptr CclAppRaw): int32 {.importc, cdecl.}\n  ## Registers every class of the component packages compiled in.\n";
    }
    for c in infos {
        let n = &c.name;
        if c.package {
            s += &format!(
                "\n# ---- {n} (a component package's)\nproc register*(app: App, T: typedesc[{n}]) = check ccl_register_packages(app.raw)\nproc as{n}*(c: Component): {n} = {n}(raw: c.raw, id: c.id)\n"
            );
        } else {
            s += &format!(
                "\n# ---- {n}\nproc ccl_register_{n}(app: ptr CclAppRaw): int32 {{.importc, cdecl.}}\nproc register*(app: App, T: typedesc[{n}]) = check ccl_register_{n}(app.raw)\nproc as{n}*(c: Component): {n} = {n}(raw: c.raw, id: c.id)\n"
            );
        }
        let method_ids: Vec<String> = c.methods.iter().map(|m| camel(m.name)).collect();
        for (p, k) in &c.props {
            let Some(t) = ty_of(*k) else { continue };
            let id = camel(p);
            if id == "name" || method_ids.contains(&id) {
                continue;
            }
            let (nt, get, set) = match t {
                Ty::Bool => ("bool", "getBool", "setBool"),
                Ty::Int => ("int", "getInt", "setInt"),
                Ty::Float => ("float", "getFloat", "setFloat"),
                Ty::Text => ("string", "getStr", "setStr"),
            };
            s += &format!(
                "proc `{id}`*(c: {n}): {nt} = c.{get}(\"{p}\")\nproc `{id}=`*(c: {n}, v: {nt}) = c.{set}(\"{p}\", v)\n"
            );
        }
        for m in &c.methods {
            s += &nim_method(n, m, "c.raw");
        }
        for (e, ty, _) in &c.events {
            let id = camel(e);
            match declared_args(ty) {
                None if args_name(ty).is_some() => {
                    // A package's own argument type: its fields by name.
                    s += &format!(
                        "proc `{id}=`*(c: {n}, h: proc(args: EventArgs)) = c.bindEvent(\"{e}\", proc(s: Component; e: EventArgs) = h(e))\nproc `{id}=`*(c: {n}, h: proc(sender: {n}; args: EventArgs)) = c.bindEvent(\"{e}\", proc(s: Component; e: EventArgs) = h(as{n}(s), e))\n"
                    );
                }
                None => {
                    s += &format!(
                        "proc `{id}=`*(c: {n}, h: proc()) = c.bindEvent(\"{e}\", h)\nproc `{id}=`*(c: {n}, h: proc(sender: {n})) = c.bindEvent(\"{e}\", proc(s: Component) = h(as{n}(s)))\n"
                    );
                }
                Some(a) => {
                    s += &format!(
                        "proc `{id}=`*(c: {n}, h: proc(args: {a})) = c.bindEvent(\"{e}\", proc(s: Component; e: EventArgs) = h({a}(raw: e.raw)))\nproc `{id}=`*(c: {n}, h: proc(sender: {n}; args: {a})) = c.bindEvent(\"{e}\", proc(s: Component; e: EventArgs) = h(as{n}(s), {a}(raw: e.raw)))\n"
                    );
                }
            }
        }
    }
    s
}

// ---------------------------------------------------------------------------
// Zig
// ---------------------------------------------------------------------------

const ZIG_KEYWORDS: &[&str] = &[
    "addrspace",
    "align",
    "allowzero",
    "and",
    "anyframe",
    "anytype",
    "asm",
    "break",
    "callconv",
    "catch",
    "comptime",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "errdefer",
    "error",
    "export",
    "extern",
    "fn",
    "for",
    "if",
    "inline",
    "linksection",
    "noalias",
    "noinline",
    "nosuspend",
    "opaque",
    "or",
    "orelse",
    "packed",
    "pub",
    "resume",
    "return",
    "struct",
    "suspend",
    "switch",
    "test",
    "threadlocal",
    "try",
    "union",
    "unreachable",
    "var",
    "volatile",
    "while",
    "type",
];

fn zid(id: &str) -> String {
    if ZIG_KEYWORDS.contains(&id) {
        format!("@\"{id}\"")
    } else {
        id.to_string()
    }
}

fn zig_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "void",
        ArgKind::Bool => "bool",
        ArgKind::Int => "i64",
        ArgKind::Float => "f64",
        ArgKind::Str | ArgKind::List => "[]const u8",
        ArgKind::Color => "u32",
        ArgKind::Ref => "ccl.Component",
        ArgKind::Rect => "ccl.Rect",
        ArgKind::Point => "ccl.Point",
    }
}

fn zig_value(p: &str, k: ArgKind) -> String {
    match k {
        ArgKind::Nil => ".nil".into(),
        ArgKind::Bool => format!(".{{ .boolean = {p} }}"),
        ArgKind::Int => format!(".{{ .int = {p} }}"),
        ArgKind::Float => format!(".{{ .float = {p} }}"),
        ArgKind::Str => format!(".{{ .str = {p} }}"),
        ArgKind::List => format!(".{{ .list = {p} }}"),
        ArgKind::Color => format!(".{{ .color = {p} }}"),
        ArgKind::Ref => format!(".{{ .ref = {p}.id }}"),
        ArgKind::Rect => format!(".{{ .rect = {p} }}"),
        ArgKind::Point => format!(".{{ .point = {p} }}"),
    }
}

fn zig_result(k: ArgKind, raw: &str) -> String {
    match k {
        ArgKind::Nil => String::new(),
        ArgKind::Bool => "asBool()".into(),
        ArgKind::Int => "asInt()".into(),
        ArgKind::Float => "asFloat()".into(),
        ArgKind::Str => "asStr()".into(),
        ArgKind::List => "asList()".into(),
        ArgKind::Color => "asColor()".into(),
        ArgKind::Ref => format!("asComponent({raw})"),
        ArgKind::Rect => "asRect()".into(),
        ArgKind::Point => "asPoint()".into(),
    }
}

/// A function calling method `m` through `call` (`self.base.call`).
fn zig_method(recv: &str, call: &str, m: &MethodSig, raw: &str) -> String {
    let mut params = format!("self: {recv}");
    let mut vals = Vec::new();
    for (p, k) in &m.params {
        // A trailing `_`: Zig forbids a parameter shadowing a declaration
        // of the struct (`text` the property, `text_` the parameter).
        let pn = format!("{}_", snake_to_camel(p));
        params += &format!(", {pn}: {}", zig_type(*k));
        vals.push(zig_value(&pn, *k));
    }
    let args = format!("&.{{ {} }}", vals.join(", "));
    let args = if vals.is_empty() {
        "&.{}".to_string()
    } else {
        args
    };
    let id = zid(&camel(m.name));
    if m.ret == ArgKind::Nil {
        format!(
            "    pub fn {id}({params}) ccl.Error!void {{\n        _ = try {call}(\"{}\", {args});\n    }}\n",
            m.name
        )
    } else {
        format!(
            "    pub fn {id}({params}) ccl.Error!{} {{\n        return (try {call}(\"{}\", {args})).{};\n    }}\n",
            zig_type(m.ret),
            m.name,
            zig_result(m.ret, raw)
        )
    }
}

fn zig(infos: &[ClassInfo]) -> String {
    let mut s = String::from(
        "//! Generated by ccl-bindgen from CCL's reflection: do not edit.\n//! A type per class (typed properties, methods, `onX` per event), a type\n//! per event argument type (`TreeNodeArgs.of(event)`), and the canvas of\n//! paint-time events (`Canvas.of(event)`).\n\nconst ccl = @import(\"ccl.zig\");\n",
    );
    // Event argument types.
    for (ty, fields) in ccl_core::methods::args_types() {
        let Some(n) = args_name(ty) else { continue };
        s += &format!(
            "\n/// `{ty}`: the arguments of an event, typed.\npub const {n} = struct {{\n    ev: ccl.Event,\n    pub fn of(ev: ccl.Event) {n} {{\n        return .{{ .ev = ev }};\n    }}\n"
        );
        for (f, k) in fields.iter() {
            let c = snake_to_camel(f);
            if c == "of" || c == "ev" {
                continue;
            }
            let get = zid(&c);
            let set = format!("set{}", upper_first(&c));
            if *k == ArgKind::Ref {
                s += &format!(
                    "    pub fn {get}(self: {n}) ccl.Error!ccl.Component {{\n        return (try self.ev.get(\"{f}\")).asComponent(self.ev.sender.raw);\n    }}\n"
                );
            } else {
                s += &format!(
                    "    pub fn {get}(self: {n}) ccl.Error!{} {{\n        return (try self.ev.get(\"{f}\")).{};\n    }}\n",
                    zig_type(*k),
                    zig_result(*k, "")
                );
            }
            s += &format!(
                "    pub fn {set}(self: {n}, v: {}) ccl.Error!void {{\n        return self.ev.set(\"{f}\", {});\n    }}\n",
                zig_type(*k),
                zig_value("v", *k)
            );
        }
        s += "};\n";
    }
    // The canvas.
    s += "\n/// The canvas of a paint-time event (`OnPaint`, `OnDrawItem`...): a pen,\n/// a brush (`setBrush(0xRRGGBB)`), a font; figures, text, images.\npub const Canvas = struct {\n    c: ccl.Canvas,\n    pub fn of(ev: ccl.Event) Canvas {\n        return .{ .c = ev.canvas() };\n    }\n";
    for m in ccl_core::methods::CANVAS {
        let sig = MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        };
        s += &zig_method("Canvas", "self.c.call", &sig, "undefined");
    }
    s += "};\n";
    if infos.iter().any(|c| c.package) {
        s += "\n/// Registers every class of the project's component packages compiled in.\nextern fn ccl_register_packages(app: *ccl.RawApp) i32;\n";
    }
    for c in infos {
        let n = &c.name;
        let (decl, reg) = if c.package {
            (String::new(), "ccl_register_packages".to_string())
        } else {
            (
                format!("extern fn ccl_register_{n}(app: *ccl.RawApp) i32;\n"),
                format!("ccl_register_{n}"),
            )
        };
        let doc = if c.package {
            "/// A class of one of the project's component packages.\n"
        } else {
            ""
        };
        s += &format!(
            "\n{decl}{doc}pub const {n} = struct {{\n    base: ccl.Component,\n    pub const class_name = \"{n}\";\n    pub fn register(app: *ccl.App) ccl.Error!void {{\n        try ccl.check({reg}(app.raw));\n    }}\n    pub fn from(comp: ccl.Component) {n} {{\n        return .{{ .base = comp }};\n    }}\n    pub fn component(self: {n}) ccl.Component {{\n        return self.base;\n    }}\n"
        );
        let reserved = ["register", "from", "base", "component", "name"];
        let method_ids: Vec<String> = c
            .methods
            .iter()
            .map(|m| camel(m.name))
            .filter(|id| !reserved.contains(&id.as_str()))
            .collect();
        for (p, k) in &c.props {
            let Some(t) = ty_of(*k) else { continue };
            let id = camel(p);
            let set_id = format!("set{}", upper_first(&id));
            if reserved.contains(&id.as_str())
                || method_ids.contains(&id)
                || method_ids.contains(&set_id)
            {
                continue;
            }
            let (zt, get, set, arg) = match t {
                Ty::Bool => ("bool", "getBool", "setBool", "bool"),
                Ty::Int => ("i64", "getInt", "setInt", "i64"),
                Ty::Float => ("f64", "getFloat", "setFloat", "f64"),
                Ty::Text => ("[]const u8", "getStr", "setStr", "[]const u8"),
            };
            s += &format!(
                "    pub fn {}(self: {n}) ccl.Error!{zt} {{\n        return self.base.{get}(\"{p}\");\n    }}\n    pub fn {set_id}(self: {n}, v: {arg}) ccl.Error!void {{\n        return self.base.{set}(\"{p}\", v);\n    }}\n",
                zid(&id)
            );
        }
        for m in &c.methods {
            if reserved.contains(&camel(m.name).as_str()) {
                continue;
            }
            s += &zig_method(n, "self.base.call", m, "self.base.raw");
        }
        for (e, ty, paint) in &c.events {
            let id = camel(e);
            let how = match (declared_args(ty), paint) {
                (None, _) => String::new(),
                (Some(a), false) => format!(" `ccl.classes.{a}.of(event)` types the arguments."),
                (Some(a), true) => format!(
                    " Paint-time: `ccl.classes.Canvas.of(event)` draws, `ccl.classes.{a}.of(event)` types the arguments."
                ),
            };
            s += &format!(
                "    /// `{e}` ({ty}): `handler(ctx, event)`.{how}\n    pub fn {}(self: {n}, ctx: anytype, comptime handler: anytype) ccl.Error!void {{\n        return self.base.bind(\"{e}\", ctx, handler);\n    }}\n",
                zid(&id)
            );
        }
        s += "};\n";
    }
    s
}

// ---------------------------------------------------------------------------
// Go
// ---------------------------------------------------------------------------

const GO_KEYWORDS: &[&str] = &[
    "break",
    "default",
    "func",
    "interface",
    "select",
    "case",
    "defer",
    "go",
    "map",
    "struct",
    "chan",
    "else",
    "goto",
    "package",
    "switch",
    "const",
    "fallthrough",
    "if",
    "range",
    "type",
    "continue",
    "for",
    "import",
    "return",
    "var",
];

/// Names the typed classes keep for the methods of `ccl.Component` (their
/// properties, methods and events of these names are not wrapped).
const GO_COMPONENT_NAMES: &[&str] = &[
    "Component",
    "ID",
    "App",
    "Find",
    "Form",
    "Name",
    "Class",
    "GetStr",
    "SetStr",
    "GetInt",
    "SetInt",
    "GetBool",
    "SetBool",
    "GetFloat",
    "SetFloat",
    "PropKind",
    "PropList",
    "MethodList",
    "Call",
    "MustCall",
    "Click",
    "ShowForm",
    "HideForm",
    "ShowModalForm",
    "Pixel",
    "Bind",
    "SetTaskbarProgress",
    "IsNone",
];

/// Names the argument types keep for the methods of `ccl.Event`.
const GO_EVENT_NAMES: &[&str] = &[
    "Event", "Sender", "Form", "Kind", "ArgsType", "Get", "MustGet", "Set", "MustSet", "Canvas",
];

/// A parameter name for Go (keywords and the receiver's name get a `_`).
fn go_param(name: &str) -> String {
    let c = snake_to_camel(name);
    if GO_KEYWORDS.contains(&c.as_str())
        || c == "c"
        || c == "cv"
        || c == "a"
        || c == "h"
        || c == "ev"
        || c.is_empty()
    {
        format!("{c}_")
    } else {
        c
    }
}

fn go_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "",
        ArgKind::Bool => "bool",
        ArgKind::Int => "int",
        ArgKind::Float => "float64",
        ArgKind::Str => "string",
        ArgKind::Color => "uint32",
        ArgKind::Ref => "Component",
        ArgKind::List => "[]string",
        ArgKind::Rect => "Rect",
        ArgKind::Point => "Point",
    }
}

fn go_value(p: &str, k: ArgKind) -> String {
    match k {
        ArgKind::Nil => "Value{}".into(),
        ArgKind::Bool => format!("Bool({p})"),
        ArgKind::Int => format!("Int({p})"),
        ArgKind::Float => format!("Float({p})"),
        ArgKind::Str => format!("Str({p})"),
        ArgKind::Color => format!("Color({p})"),
        ArgKind::Ref => format!("Ref({p})"),
        ArgKind::List => format!("List({p})"),
        ArgKind::Rect => format!("RectV({p})"),
        ArgKind::Point => format!("PointV({p})"),
    }
}

fn go_result(k: ArgKind, app: &str) -> String {
    match k {
        ArgKind::Nil => String::new(),
        ArgKind::Bool => "AsBool()".into(),
        ArgKind::Int => "AsInt()".into(),
        ArgKind::Float => "AsFloat()".into(),
        ArgKind::Str => "AsStr()".into(),
        ArgKind::List => "AsList()".into(),
        ArgKind::Color => "AsColor()".into(),
        ArgKind::Ref => format!("AsComponent({app})"),
        ArgKind::Rect => "AsRect()".into(),
        ArgKind::Point => "AsPoint()".into(),
    }
}

/// A Go method calling method `m` through `call` (`c.MustCall`) on receiver `recv`.
fn go_method(recv: &str, rname: &str, call: &str, app: &str, m: &MethodSig) -> String {
    let mut params = Vec::new();
    let mut vals = Vec::new();
    for (p, k) in &m.params {
        let pn = go_param(p);
        params.push(format!("{pn} {}", go_type(*k)));
        vals.push(go_value(&pn, *k));
    }
    let args = if vals.is_empty() {
        String::new()
    } else {
        format!(", {}", vals.join(", "))
    };
    let id = upper_first(m.name);
    let call = format!("{rname}.{call}(\"{}\"{args})", m.name);
    if m.ret == ArgKind::Nil {
        format!(
            "func ({rname} {recv}) {id}({}) {{\n\t{call}\n}}\n\n",
            params.join(", ")
        )
    } else {
        format!(
            "func ({rname} {recv}) {id}({}) {} {{\n\treturn {call}.{}\n}}\n\n",
            params.join(", "),
            go_type(m.ret),
            go_result(m.ret, app)
        )
    }
}

fn go(infos: &[ClassInfo]) -> String {
    let mut s = String::from(
        "// Code generated by ccl-bindgen from CCL's reflection; DO NOT EDIT.\n//\n// A type per class (typed properties, methods, an On<Event> binder per\n// event), a type per event argument type (ccl.KeyArgs...) and the canvas of\n// paint-time events.  The typed wrappers panic with an *Error when CCL\n// refuses (see the package documentation); Component has the checked calls.\n\npackage ccl\n\n/*\n#cgo CFLAGS: -I${SRCDIR}/../../capi/include\n#include \"ccl_classes.h\"\n*/\nimport \"C\"\n\n",
    );
    let all_args = ccl_core::methods::args_types();
    for (ty, fields) in &all_args {
        let Some(n) = args_name(ty) else { continue };
        s += &format!(
            "// {n} is the arguments of an event (`{ty}`), typed.\ntype {n} struct{{ Event }}\n\n"
        );
        for (f, k) in fields.iter() {
            let c = upper_first(&snake_to_camel(f));
            if c.is_empty() || GO_EVENT_NAMES.contains(&c.as_str()) {
                continue;
            }
            if *k == ArgKind::Ref {
                s += &format!(
                    "func (a {n}) {c}() Component {{\n\treturn a.MustGet(\"{f}\").AsComponent(a.Sender.app)\n}}\n\n"
                );
            } else {
                s += &format!(
                    "func (a {n}) {c}() {} {{\n\treturn a.MustGet(\"{f}\").{}\n}}\n\n",
                    go_type(*k),
                    go_result(*k, "")
                );
            }
            s += &format!(
                "func (a {n}) Set{c}(v {}) {{\n\ta.MustSet(\"{f}\", {})\n}}\n\n",
                go_type(*k),
                go_value("v", *k)
            );
        }
    }
    s += "// Canvas is the canvas of a paint-time event (OnPaint, OnDrawItem...): a pen,\n// a brush, a font; figures, text, images.\ntype Canvas struct{ ev Event }\n\n// Canvas is the canvas of a paint-time event.\nfunc (e Event) Canvas() Canvas { return Canvas{ev: e} }\n\n";
    for m in ccl_core::methods::CANVAS {
        let sig = MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        };
        s += &go_method("Canvas", "cv", "ev.canvasCall", "cv.ev.Sender.app", &sig);
    }
    for c in infos.iter().filter(|c| !c.package) {
        let n = &c.name;
        s += &format!(
            "// ---- {n}\n\n// {n} is a {n} component (a typed Component).\ntype {n} struct{{ Component }}\n\n// As{n} is c as a {n} (no check of its class).\nfunc As{n}(c Component) {n} {{ return {n}{{c}} }}\n\n// Register{n} registers the {n} class with the app (links only it).\nfunc Register{n}(app *App) error {{\n\treturn check(C.ccl_register_{n}(app.raw), \"register {n}\")\n}}\n\n"
        );
        let mut used: Vec<String> = GO_COMPONENT_NAMES.iter().map(|s| s.to_string()).collect();
        let mut method_src = String::new();
        for m in &c.methods {
            let id = upper_first(m.name);
            if used.contains(&id) {
                continue;
            }
            used.push(id);
            method_src += &go_method(n, "c", "MustCall", "c.app", m);
        }
        let mut prop_src = String::new();
        for (p, k) in &c.props {
            let Some(t) = ty_of(*k) else { continue };
            let id = upper_first(p);
            let set_id = format!("Set{id}");
            if used.contains(&id) || used.contains(&set_id) {
                continue;
            }
            used.push(id.clone());
            used.push(set_id.clone());
            let (gt, get, set) = match t {
                Ty::Bool => ("bool", "GetBool", "SetBool"),
                Ty::Int => ("int", "GetInt", "SetInt"),
                Ty::Float => ("float64", "GetFloat", "SetFloat"),
                Ty::Text => ("string", "GetStr", "SetStr"),
            };
            prop_src += &format!(
                "func (c {n}) {id}() {gt} {{\n\tv, err := c.{get}(\"{p}\")\n\tmust(err)\n\treturn v\n}}\n\nfunc (c {n}) {set_id}(v {gt}) {{\n\tmust(c.{set}(\"{p}\", v))\n}}\n\n"
            );
        }
        let mut event_src = String::new();
        for (e, ty, _) in &c.events {
            let id = upper_first(e);
            if used.contains(&id) {
                continue;
            }
            used.push(id.clone());
            match declared_args(ty) {
                None if args_name(ty).is_some() => {
                    event_src += &format!(
                        "// {id} binds a handler to `{e}` ({ty}).\nfunc (c {n}) {id}(h func(sender {n}, args Event)) {{\n\tmust(c.Bind(\"{e}\", func(ev Event) {{ h({n}{{ev.Sender}}, ev) }}))\n}}\n\n"
                    )
                }
                None => {
                    event_src += &format!(
                        "// {id} binds a handler to `{e}`.\nfunc (c {n}) {id}(h func(sender {n})) {{\n\tmust(c.Bind(\"{e}\", func(ev Event) {{ h({n}{{ev.Sender}}) }}))\n}}\n\n"
                    )
                }
                Some(a) => {
                    event_src += &format!(
                        "// {id} binds a handler to `{e}` ({ty}).\nfunc (c {n}) {id}(h func(sender {n}, args {a})) {{\n\tmust(c.Bind(\"{e}\", func(ev Event) {{ h({n}{{ev.Sender}}, {a}{{ev}}) }}))\n}}\n\n"
                    )
                }
            }
        }
        s += &prop_src;
        s += &method_src;
        s += &event_src;
    }
    s
}

/// A form's Zig unit: its components, typed, and the methods its `.rfm`
/// names bound to a handler struct's functions of the same name.
fn zig_form(app: &mut App, rfm_path: &str) -> String {
    let text = std::fs::read_to_string(rfm_path).unwrap_or_else(|e| panic!("{rfm_path}: {e}"));
    let report = ccl_core::rfm::load(app, &text).unwrap_or_else(|e| panic!("{rfm_path}: {e}"));
    let root = report.root.expect("a root component");
    let form_name = app.get_dyn(root).unwrap().name().to_string();
    let mut comps: Vec<(String, String)> = Vec::new();
    let mut stack: Vec<ComponentId> = vec![root];
    while let Some(id) = stack.pop() {
        for o in app.registry.owned_by(id) {
            if let Some(c) = app.get_dyn(o) {
                if !c.name().is_empty() {
                    comps.push((c.name().to_string(), c.class_name().to_string()));
                }
                stack.push(o);
            }
        }
    }
    comps.sort();
    let mut classes: Vec<&str> = comps.iter().map(|(_, c)| c.as_str()).collect();
    let root_class = app.get_dyn(root).unwrap().class_name().to_string();
    classes.push(&root_class);
    classes.sort();
    classes.dedup();
    // Methods the form names (OnX = Method).
    let mut methods: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if k.len() > 2
                && k[..2].eq_ignore_ascii_case("on")
                && !v.is_empty()
                && v.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !methods.contains(&v.to_string())
            {
                methods.push(v.to_string());
            }
        }
    }
    let file = std::path::Path::new(rfm_path)
        .file_name()
        .unwrap()
        .to_string_lossy();
    let mut s = format!(
        "//! The form {form_name} ({file}): generated by ccl-bindgen; the IDE keeps it\n//! in step with the designer.  Handlers go in your own file.\n\nconst ccl = @import(\"ccl\");\nconst cls = ccl.classes;\n\npub const {form_name} = struct {{\n    base: ccl.Component,\n\n    pub const rfm = @embedFile(\"{file}\");\n\n    /// Registers only the classes this form uses (so only they are linked).\n    pub fn registerClasses(app: *ccl.App) ccl.Error!void {{\n"
    );
    for c in &classes {
        s += &format!("        try cls.{c}.register(app);\n");
    }
    s += &format!(
        "    }}\n\n    /// Loads the form; each method the .rfm names (`OnClick = Button1Click`)\n    /// is bound to `handlers`' function of that name in camelCase\n    /// (`button1Click(handlers, form, event)`), when it has one.\n    pub fn create(app: *ccl.App, handlers: anytype) ccl.Error!{form_name} {{\n        const H = @typeInfo(@TypeOf(handlers)).pointer.child;\n"
    );
    for m in &methods {
        let f = camel(m);
        s += &format!(
            "        if (@hasDecl(H, \"{f}\")) try app.registerMethod(\"{m}\", handlers, struct {{\n            fn call(h: @TypeOf(handlers), ev: ccl.Event) void {{\n                ccl.handleResult(H.{f}(h, {form_name}{{ .base = ev.form() }}, ev));\n            }}\n        }}.call);\n"
        );
    }
    s += &format!(
        "        return .{{ .base = try app.loadForm(rfm) }};\n    }}\n\n    pub fn show(self: {form_name}) ccl.Error!void {{\n        return ccl.check(ccl.c.ccl_show_form(self.base.raw, self.base.id));\n    }}\n    /// The form as its class (`form.form().showModal()`).\n    pub fn form(self: {form_name}) cls.{root_class} {{\n        return cls.{root_class}.from(self.base);\n    }}\n"
    );
    for (name, class) in &comps {
        s += &format!(
            "    pub fn {name}(self: {form_name}) cls.{class} {{\n        return cls.{class}.from(self.base.find(\"{name}\"));\n    }}\n"
        );
    }
    s += "};\n";
    s
}

// ---------------------------------------------------------------------------
// OCaml: `ccl-bindgen classes ocaml [DIR]` writes a dune library's generated files (a module per
// class, `args.ml`, `canvas.ml`, a register stub per class); the hand-written core (`app.ml`, the C
// stubs) is in bindings/ocaml/ccl.  Without DIR the files are printed one after another, each after
// a `(* ==== file NAME ==== *)` line (the golden test's form).
// ---------------------------------------------------------------------------

const OCAML_KEYWORDS: &[&str] = &[
    "and",
    "as",
    "assert",
    "asr",
    "begin",
    "class",
    "constraint",
    "do",
    "done",
    "downto",
    "else",
    "end",
    "exception",
    "external",
    "false",
    "for",
    "fun",
    "function",
    "functor",
    "if",
    "in",
    "include",
    "inherit",
    "initializer",
    "land",
    "lazy",
    "let",
    "lor",
    "lsl",
    "lsr",
    "lxor",
    "match",
    "method",
    "mod",
    "module",
    "mutable",
    "new",
    "nonrec",
    "object",
    "of",
    "open",
    "or",
    "private",
    "rec",
    "sig",
    "struct",
    "then",
    "to",
    "true",
    "try",
    "type",
    "val",
    "virtual",
    "when",
    "while",
    "with",
];

/// `ClientWidth` -> `client_width`, `HTMLText` -> `html_text`, `OnClick` -> `on_click`, `can_close` stays.
fn ml_snake(name: &str) -> String {
    let chars: Vec<char> = name.trim_end_matches('_').chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev_lower =
                i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let acronym_end = i > 0
                && chars[i - 1].is_ascii_uppercase()
                && chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev_lower || acronym_end {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A value name: snake case, never a keyword or a name starting with a digit.
fn ml_id(name: &str) -> String {
    let s = ml_snake(name);
    if s.starts_with(|c: char| c.is_ascii_digit()) || s.is_empty() {
        format!("v{s}")
    } else if OCAML_KEYWORDS.contains(&s.as_str()) {
        format!("{s}_")
    } else {
        s
    }
}

/// A constructor name of an enumeration identifier (`taLeftJustify` -> `TaLeftJustify`).
fn ml_ctor(ident: &str) -> String {
    let clean: String = ident
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    match clean.chars().next() {
        Some(c) if c.is_ascii_lowercase() => upper_first(&clean),
        Some(c) if c.is_ascii_uppercase() => clean,
        _ => format!("V{clean}"),
    }
}

fn ml_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "unit",
        ArgKind::Bool => "bool",
        ArgKind::Int | ArgKind::Color => "int",
        ArgKind::Float => "float",
        ArgKind::Str => "string",
        ArgKind::Ref => "App.component",
        ArgKind::List => "string list",
        ArgKind::Rect => "int * int * int * int",
        ArgKind::Point => "int * int",
    }
}

/// The `App.value` of OCaml expression `p`.
fn ml_value(p: &str, k: ArgKind) -> String {
    match k {
        ArgKind::Nil => "App.Nil".into(),
        ArgKind::Bool => format!("App.Bool {p}"),
        ArgKind::Int => format!("App.Int {p}"),
        ArgKind::Float => format!("App.Float {p}"),
        ArgKind::Str => format!("App.Str {p}"),
        ArgKind::Color => format!("App.Color {p}"),
        ArgKind::Ref => format!("App.Ref {p}.App.id"),
        ArgKind::List => format!("App.List {p}"),
        ArgKind::Rect => format!("(let (a, b, c, d) = {p} in App.Rect (a, b, c, d))"),
        ArgKind::Point => format!("(let (a, b) = {p} in App.Point (a, b))"),
    }
}

/// The OCaml result of `App.value` expression `r`; `app` is the OCaml expression of the app.
fn ml_result(k: ArgKind, r: &str, app: &str) -> String {
    match k {
        ArgKind::Nil => format!("ignore {r}"),
        ArgKind::Bool => format!("Value.to_bool {r}"),
        ArgKind::Int => format!("Value.to_int {r}"),
        ArgKind::Float => format!("Value.to_float {r}"),
        ArgKind::Str => format!("Value.to_string {r}"),
        ArgKind::Color => format!("Value.to_color {r}"),
        ArgKind::Ref => format!("Value.to_component {app} {r}"),
        ArgKind::List => format!("Value.to_list {r}"),
        ArgKind::Rect => format!("Value.to_rect {r}"),
        ArgKind::Point => format!("Value.to_point {r}"),
    }
}

fn ml_ret_type(k: ArgKind) -> String {
    if k == ArgKind::Ref {
        "App.component option".into()
    } else {
        ml_type(k).into()
    }
}

/// A function calling method `m` through `call` (an OCaml function `name -> value list -> value`).
fn ml_method(recv: &str, call: &str, app: &str, m: &MethodSig) -> String {
    let mut params = format!("({recv})");
    let mut vals = Vec::new();
    let mut seen: Vec<String> = vec![recv.split(' ').next().unwrap_or("x").to_string()];
    for (p, k) in &m.params {
        let mut id = ml_id(p);
        while seen.contains(&id) {
            id.push('_');
        }
        seen.push(id.clone());
        params += &format!(" ~({id} : {})", ml_type(*k));
        vals.push(ml_value(&id, *k));
    }
    let id = ml_id(m.name);
    let ret = ml_ret_type(m.ret);
    format!(
        "let {id} {params} : {ret} =\n  {}\n\n",
        ml_result(
            m.ret,
            &format!("({call} \"{}\" [ {} ])", m.name, vals.join("; ")),
            app
        )
    )
}

/// The module of event argument type `ty` (fields typed).
fn ml_args_module(n: &str, ty: &str, fields: &[(&'static str, ArgKind)]) -> String {
    let mut s = format!(
        "(** [{ty}]: the arguments of an event, typed (valid while the handler runs). *)\nmodule {n} = struct\n  type t = App.args\n\n  let of_args (a : App.args) : t = a\n  let args_type = \"{ty}\"\n\n"
    );
    let mut used: Vec<String> = vec!["t".into(), "of_args".into(), "args_type".into()];
    for (f, k) in fields.iter() {
        let id = ml_id(f);
        if used.contains(&id) || used.contains(&format!("set_{id}")) {
            continue;
        }
        used.push(id.clone());
        used.push(format!("set_{id}"));
        let get = format!("App.args_get a \"{f}\"");
        // The few fields with a variant or bit set of their own.
        match (n, *f) {
            (_, "shift") if *k == ArgKind::Int => {
                s += &format!(
                    "  (** The keys held, as a list. *)\n  let shift (a : t) : Consts.shift list = Consts.shift_of_int (Value.to_int ({get}))\n\n  let shift_bits (a : t) : int = Value.to_int ({get})\n\n"
                );
            }
            ("MouseArgs", "button") if *k == ArgKind::Int => {
                s += &format!(
                    "  let button (a : t) : Consts.mouse_button = Consts.mouse_button_of_int (Value.to_int ({get}))\n\n"
                );
            }
            ("CloseArgs", "action") if *k == ArgKind::Int => {
                s += &format!(
                    "  let action (a : t) : Consts.close_action = Consts.close_action_of_int (Value.to_int ({get}))\n\n  let set_action (a : t) (v : Consts.close_action) = App.args_set a \"{f}\" (App.Int (Consts.close_action_to_int v))\n\n"
                );
            }
            _ if *k == ArgKind::Ref => {
                s += &format!(
                    "  let {id} (a : t) : App.component option = Value.to_component a.App.args_app ({get})\n\n  let set_{id} (a : t) (v : App.component option) =\n    App.args_set a \"{f}\" (App.Ref (match v with Some c -> c.App.id | None -> -1))\n\n"
                );
            }
            _ => {
                s += &format!(
                    "  let {id} (a : t) : {} = {}\n\n  let set_{id} (a : t) (v : {}) = App.args_set a \"{f}\" ({})\n\n",
                    ml_type(*k),
                    ml_result(*k, &format!("({get})"), "a.App.args_app"),
                    ml_type(*k),
                    ml_value("v", *k)
                );
            }
        }
    }
    s += "end\n\n";
    s
}

/// The enumeration type of property `prop` with `values` (the OCaml type name, the type and its two conversions);
/// `None` when the identifiers do not make distinct constructors.
fn ml_enum(prop: &str, values: &[String]) -> Option<(String, String)> {
    let ty = {
        let t = ml_id(prop);
        if t == "t" { "t_".to_string() } else { t }
    };
    let ctors: Vec<String> = values.iter().map(|v| ml_ctor(v)).collect();
    let mut sorted = ctors.clone();
    sorted.sort();
    sorted.dedup();
    if values.is_empty() || sorted.len() != ctors.len() {
        return None;
    }
    let mut s = format!("type {ty} =\n");
    for c in &ctors {
        s += &format!("  | {c}\n");
    }
    s += &format!("\nlet {ty}_to_string : {ty} -> string = function\n");
    for (c, v) in ctors.iter().zip(values) {
        s += &format!("  | {c} -> \"{v}\"\n");
    }
    s += &format!("\nlet {ty}_of_string (s : string) : {ty} =\n  match s with\n");
    for (c, v) in ctors.iter().zip(values) {
        s += &format!("  | \"{v}\" -> {c}\n");
    }
    s += &format!("  | other -> raise (App.Error (-4, \"{prop}: unknown value \" ^ other))\n\n");
    Some((ty, s))
}

/// One class's module.
fn ml_class(c: &ClassInfo) -> String {
    let n = &c.name;
    let reg = if c.package {
        "ccl_ml_register_packages".to_string()
    } else {
        format!("ccl_ml_register_{n}")
    };
    let mut s = format!(
        "(* Generated by ccl-bindgen from CCL's reflection: do not edit. *)\n\n(** The CCL class [{n}]: typed properties (a getter and a [set_] setter), methods with labeled arguments, and an [on_] binder per event. *)\n\n"
    );
    s += &format!(
        "type t = {{ base : App.component }}\n\nlet class_name = \"{n}\"\n\nexternal register_raw : App.t -> unit = \"{reg}\"\n\n(** Registers the class with the app (links only this class). *)\nlet register (app : App.t) = register_raw app\n\n(** [c] as a {n} (no check of its class). *)\nlet of_component (c : App.component) : t = {{ base = c }}\n\nlet to_component (x : t) : App.component = x.base\n\n(** The {n} called [name] in [owner]. *)\nlet find (owner : App.component) name : t = {{ base = App.find owner name }}\n\n"
    );
    let mut used: Vec<String> = [
        "t",
        "class_name",
        "register_raw",
        "register",
        "of_component",
        "to_component",
        "find",
        "name",
    ]
    .map(String::from)
    .to_vec();
    let mut body = String::new();
    let method_ids: Vec<String> = c.methods.iter().map(|m| ml_id(m.name)).collect();
    for (p, k) in &c.props {
        let Some(t) = ty_of(*k) else { continue };
        let id = ml_id(p);
        let set_id = format!("set_{id}");
        if used.contains(&id)
            || used.contains(&set_id)
            || method_ids.contains(&id)
            || method_ids.contains(&set_id)
        {
            continue;
        }
        let enum_ty = (*k == PropKind::Ident)
            .then(|| {
                c.enums
                    .iter()
                    .find(|(e, _)| e == p)
                    .and_then(|(_, v)| ml_enum(p, v))
            })
            .flatten();
        if let Some((ty, text)) = enum_ty {
            if used.contains(&ty) || used.contains(&format!("{ty}_to_string")) {
                continue;
            }
            used.extend([
                ty.clone(),
                format!("{ty}_to_string"),
                format!("{ty}_of_string"),
                id.clone(),
                set_id.clone(),
            ]);
            s += &text;
            body += &format!(
                "let {id} (x : t) : {ty} = {ty}_of_string (App.get_str x.base \"{p}\")\n\nlet {set_id} (x : t) (v : {ty}) = App.set_str x.base \"{p}\" ({ty}_to_string v)\n\n"
            );
            continue;
        }
        used.push(id.clone());
        used.push(set_id.clone());
        let (ot, get, set) = match t {
            Ty::Bool => ("bool", "get_bool", "set_bool"),
            Ty::Int => ("int", "get_int", "set_int"),
            Ty::Float => ("float", "get_float", "set_float"),
            Ty::Text => ("string", "get_str", "set_str"),
        };
        body += &format!(
            "let {id} (x : t) : {ot} = App.{get} x.base \"{p}\"\n\nlet {set_id} (x : t) (v : {ot}) = App.{set} x.base \"{p}\" v\n\n"
        );
    }
    s += &body;
    for m in &c.methods {
        let id = ml_id(m.name);
        if used.contains(&id) {
            continue;
        }
        used.push(id);
        s += &ml_method("x : t", "App.call x.base", "x.base.App.app", m);
    }
    for (e, ty, _) in &c.events {
        let id = ml_id(e);
        if used.contains(&id) {
            continue;
        }
        used.push(id.clone());
        match declared_args(ty) {
            None if args_name(ty).is_some() => {
                s += &format!(
                    "(** Binds a handler to [{e}] ({ty}; the arguments untyped). *)\nlet {id} (x : t) (h : t -> App.args -> unit) = App.bind x.base \"{e}\" (fun ev -> h {{ base = ev.App.sender }} ev.App.args)\n\n"
                )
            }
            None => {
                s += &format!(
                    "(** Binds a handler to [{e}]. *)\nlet {id} (x : t) (h : t -> unit) = App.bind x.base \"{e}\" (fun ev -> h {{ base = ev.App.sender }})\n\n"
                )
            }
            Some(a) => {
                s += &format!(
                    "(** Binds a handler to [{e}] ({ty}). *)\nlet {id} (x : t) (h : t -> Args.{a}.t -> unit) = App.bind x.base \"{e}\" (fun ev -> h {{ base = ev.App.sender }} (Args.{a}.of_args ev.App.args))\n\n"
                )
            }
        }
    }
    s
}

/// The generated files of the OCaml library: (name, text).
fn ocaml(infos: &[ClassInfo]) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut a = String::from(
        "(* Generated by ccl-bindgen from CCL's reflection: do not edit. *)\n\n(** The arguments of events, a module per argument type ([Args.MouseArgs], [Args.KeyArgs] ...). *)\n\n",
    );
    for (ty, fields) in ccl_core::methods::args_types() {
        if let Some(n) = args_name(ty) {
            a += &ml_args_module(&n, ty, fields);
        }
    }
    files.push(("args.ml".into(), a));
    let mut cv = String::from(
        "(* Generated by ccl-bindgen from CCL's reflection: do not edit. *)\n\n(** The canvas of a paint-time event ([OnPaint], [OnDrawItem] ...): a pen, a brush, a font; figures, text, images. *)\n\ntype t = App.args\n\n(** The canvas of the event. *)\nlet of_event (ev : App.event) : t = ev.App.args\n\nlet call (c : t) name (args : App.value list) : App.value = App.canvas_call_raw c.App.ptr name (Array.of_list args)\n\n",
    );
    for m in ccl_core::methods::CANVAS {
        let sig = MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        };
        cv += &ml_method("c : t", "call c", "c.App.args_app", &sig);
    }
    files.push(("canvas.ml".into(), cv));
    let header = "/* Generated by ccl-bindgen: do not edit. */\n#include <caml/mlvalues.h>\n#include \"ccl_classes.h\"\n#include \"ccl_ml.h\"\n\n";
    let mut packages = false;
    for c in infos {
        let n = &c.name;
        files.push((format!("{n}.ml"), ml_class(c)));
        if c.package {
            packages = true;
        } else {
            files.push((format!("{n}_stubs.c"), format!("{header}CAMLprim value ccl_ml_register_{n}(value app) {{\n    int32_t s = ccl_register_{n}((CclApp *)Long_val(app));\n    if (s < 0) ccl_ml_fail(s);\n    return Val_unit;\n}}\n")));
        }
    }
    if packages {
        files.push(("packages_stubs.c".into(), format!("{header}int32_t ccl_register_packages(CclApp *app);\n\nCAMLprim value ccl_ml_register_packages(value app) {{\n    int32_t s = ccl_register_packages((CclApp *)Long_val(app));\n    if (s < 0) ccl_ml_fail(s);\n    return Val_unit;\n}}\n")));
    }
    files
}

/// The files one after another, each after a `(* ==== file NAME ==== *)` line.
fn ocaml_concat(files: &[(String, String)]) -> String {
    files
        .iter()
        .map(|(n, t)| format!("(* ==== file {n} ==== *)\n{t}"))
        .collect()
}

/// Writes `files` into `dir`; the generated files of an earlier run that are no longer made are removed.
fn ocaml_write(dir: &std::path::Path, files: &[(String, String)]) {
    std::fs::create_dir_all(dir).expect("create the output folder");
    let generated = |n: &str| {
        (n.ends_with("_stubs.c") && n != "ccl_stubs.c")
            || (n.ends_with(".ml")
                && std::fs::read_to_string(dir.join(n))
                    .is_ok_and(|t| t.starts_with("(* Generated by ccl-bindgen")))
    };
    for e in std::fs::read_dir(dir)
        .expect("read the output folder")
        .flatten()
    {
        let n = e.file_name().to_string_lossy().to_string();
        if generated(&n) && !files.iter().any(|(f, _)| *f == n) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    for (n, t) in files {
        if std::fs::read_to_string(dir.join(n)).ok().as_deref() != Some(t.as_str()) {
            std::fs::write(dir.join(n), t).expect("write a file");
        }
    }
}

// ---------------------------------------------------------------------------
// Haskell: `ccl-bindgen classes haskell [DIR]` writes the generated modules of the `ccl-ffi` package
// (`Ccl.<Class>` per class, `Ccl.Args`, `Ccl.Canvas`, `Ccl.Enums`, `modules.txt`); the hand-written core
// `Ccl` (the foreign imports of ccl.h, apps, components, events) is bindings/haskell/Ccl.hs.  Without DIR
// the files are printed one after another, each after a `-- ==== file NAME ====` line (the golden
// test's form; bindings/haskell/Ccl holds the checked-in copy).
// ---------------------------------------------------------------------------

const HS_KEYWORDS: &[&str] = &[
    "case",
    "class",
    "data",
    "default",
    "deriving",
    "do",
    "else",
    "foreign",
    "if",
    "import",
    "in",
    "infix",
    "infixl",
    "infixr",
    "instance",
    "let",
    "module",
    "newtype",
    "of",
    "then",
    "type",
    "where",
    "mdo",
    "rec",
    "proc",
    "forall",
    "qualified",
    "as",
    "hiding",
    "family",
    "role",
    "pattern",
    "stock",
    "anyclass",
    "via",
    "static",
];

/// A function name: lower camel case, never a keyword (`type` -> `type'`) or a digit first.
fn hs_id(name: &str) -> String {
    let c = camel(&snake_to_camel(name));
    let c = if c.is_empty() { "v".to_string() } else { c };
    let c = if c.starts_with(|ch: char| ch.is_ascii_digit()) {
        format!("v{c}")
    } else {
        c
    };
    if HS_KEYWORDS.contains(&c.as_str()) {
        format!("{c}'")
    } else {
        c
    }
}

fn hs_setter(id: &str) -> String {
    format!("set{}", upper_first(id.trim_end_matches('\'')))
}

fn hs_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "()",
        ArgKind::Bool => "Bool",
        ArgKind::Int | ArgKind::Color => "Int",
        ArgKind::Float => "Double",
        ArgKind::Str => "String",
        ArgKind::Ref => "Maybe R.Component",
        ArgKind::List => "[String]",
        ArgKind::Rect => "R.Rect",
        ArgKind::Point => "R.Point",
    }
}

/// The `R.Value` of parameter `p`; `app` is an expression for the app pointer (a `Ref` none needs one).
fn hs_value(p: &str, k: ArgKind, app: &str) -> String {
    match k {
        ArgKind::Nil => "R.VNil".into(),
        ArgKind::Bool => format!("R.VBool {p}"),
        ArgKind::Int => format!("R.VInt {p}"),
        ArgKind::Float => format!("R.VFloat {p}"),
        ArgKind::Str => format!("R.VStr {p}"),
        ArgKind::Color => format!("R.VColor {p}"),
        ArgKind::Ref => format!("R.VRef (maybe (R.noComponent ({app})) id {p})"),
        ArgKind::List => format!("R.VList {p}"),
        ArgKind::Rect => format!("R.VRect {p}"),
        ArgKind::Point => format!("R.VPoint {p}"),
    }
}

fn hs_result(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "",
        ArgKind::Bool => "R.asBool",
        ArgKind::Int => "R.asInt",
        ArgKind::Float => "R.asFloat",
        ArgKind::Str => "R.asStr",
        ArgKind::Color => "R.asColor",
        ArgKind::Ref => "R.asComponent",
        ArgKind::List => "R.asList",
        ArgKind::Rect => "R.asRect",
        ArgKind::Point => "R.asPoint",
    }
}

/// A function calling method `m`: `pat` is the first parameter's pattern, `ty` its type, `call` the call
/// (`R.callMethod c`), `app` an expression for the app pointer.
fn hs_method(id: &str, ty: &str, pat: &str, call: &str, app: &str, m: &MethodSig) -> String {
    let mut sig: Vec<String> = m
        .params
        .iter()
        .map(|(_, k)| hs_type(*k).to_string())
        .collect();
    sig.push(if m.ret == ArgKind::Nil {
        "IO ()".to_string()
    } else {
        format!("IO ({})", hs_type(m.ret))
    });
    let vars: String = (0..m.params.len()).map(|i| format!(" a{i}")).collect();
    let vals = m
        .params
        .iter()
        .enumerate()
        .map(|(i, (_, k))| hs_value(&format!("a{i}"), *k, app))
        .collect::<Vec<_>>()
        .join(", ");
    let doc: Vec<String> = m
        .params
        .iter()
        .map(|(p, k)| format!("{p}: {k:?}"))
        .collect();
    let body = if m.ret == ArgKind::Nil {
        format!("() <$ {call} \"{}\" [{vals}]", m.name)
    } else {
        format!("{} <$> {call} \"{}\" [{vals}]", hs_result(m.ret), m.name)
    };
    format!(
        "-- | @{}({}): {:?}@.\n{id} :: {ty} -> {}\n{id} {pat}{vars} = {body}\n\n",
        m.name,
        doc.join(", "),
        m.ret,
        sig.join(" -> ")
    )
}

/// The ident enumerations (`Align`: `alNone`, `alTop`...): a Haskell type each.
struct HsEnums {
    /// (class, property lowercase) -> type name.
    of: std::collections::HashMap<(String, String), String>,
    /// (type name, identifiers).
    defs: Vec<(String, Vec<String>)>,
}

fn hs_enums(app: &App, infos: &[ClassInfo]) -> HsEnums {
    let class_names: Vec<&str> = infos.iter().map(|c| c.name.as_str()).collect();
    let mut e = HsEnums {
        of: Default::default(),
        defs: Vec::new(),
    };
    for c in infos {
        let Some(probe) = app.classes.construct(&c.name) else {
            continue;
        };
        for (p, k) in &c.props {
            if *k != PropKind::Ident {
                continue;
            }
            let Some(values) = probe.enum_values(p) else {
                continue;
            };
            let values: Vec<String> = values.iter().map(|v| v.to_string()).collect();
            if values.is_empty() {
                continue;
            }
            let name = match e
                .defs
                .iter()
                .find(|(n, v)| *v == values && n.starts_with(&upper_first(&snake_to_camel(p))))
            {
                Some((n, _)) => n.clone(),
                None => {
                    let mut name = upper_first(&snake_to_camel(p));
                    if class_names.contains(&name.as_str())
                        || [
                            "Bool", "Int", "Double", "String", "Maybe", "Either", "Ordering",
                            "Char", "IO", "Integer", "Float", "Word",
                        ]
                        .contains(&name.as_str())
                    {
                        name.push_str("Kind");
                    }
                    if e.defs.iter().any(|(n, _)| *n == name) {
                        name = format!("{}{name}", c.name);
                    }
                    let base = name.clone();
                    let mut n = 2;
                    while e.defs.iter().any(|(x, _)| *x == name)
                        || class_names.contains(&name.as_str())
                    {
                        name = format!("{base}{n}");
                        n += 1;
                    }
                    e.defs.push((name.clone(), values));
                    name
                }
            };
            e.of.insert((c.name.clone(), p.to_ascii_lowercase()), name);
        }
    }
    e
}

/// `alClient` -> `AlClient`; anything that is not a name character becomes `_`.
fn hs_con(v: &str) -> String {
    let s: String = v
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = upper_first(&s);
    if s.starts_with(|c: char| !c.is_ascii_uppercase()) {
        format!("V{s}")
    } else {
        s
    }
}

fn hs_enums_module(e: &HsEnums) -> String {
    let mut s = String::from(
        "-- Generated by ccl-bindgen from CCL's reflection: do not edit.\n\n-- | The enumerations of properties (CCL transports them as identifiers such as @alClient@): a data type\n-- each, 'Enum' and 'Bounded', with their names in 'R.CclIdent'.\nmodule Ccl.Enums where\n\nimport qualified Ccl as R\n\n",
    );
    // A constructor name used by one enumeration only is its identifier; one shared gets the type's name in front.
    let mut count: std::collections::HashMap<String, usize> = Default::default();
    for (_, vals) in &e.defs {
        for v in vals {
            *count.entry(hs_con(v)).or_default() += 1;
        }
    }
    for (name, vals) in &e.defs {
        let mut cons: Vec<String> = Vec::new();
        for v in vals {
            let mut c = hs_con(v);
            if count[&c] > 1 || cons.contains(&c) {
                c = format!("{name}{c}");
            }
            let base = c.clone();
            let mut n = 2;
            while cons.contains(&c) {
                c = format!("{base}{n}");
                n += 1;
            }
            cons.push(c);
        }
        let names = vals
            .iter()
            .map(|v| format!("{v:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        s += &format!(
            "data {name} = {} deriving (Eq, Ord, Show, Enum, Bounded)\n\ninstance R.CclIdent {name} where\n  identNames _ = [{names}]\n\n",
            cons.join(" | ")
        );
    }
    s
}

fn hs_args_module() -> String {
    let mut s = String::from(
        "-- Generated by ccl-bindgen from CCL's reflection: do not edit.\n\n-- | The arguments of events, a type per argument type ('KeyArgs'...): an 'R.Event' with typed fields.\n-- A field is @<type><Field>@ (@mouseX@, @keyKey@, @closeQueryCanClose@) and its setter @set<Type><Field>@.\nmodule Ccl.Args where\n\nimport qualified Ccl as R\n\n",
    );
    for (ty, fields) in ccl_core::methods::args_types() {
        let Some(n) = args_name(ty) else { continue };
        let prefix = camel(n.trim_end_matches("Args"));
        s += &format!(
            "-- | The arguments of @{ty}@ events.\nnewtype {n} = {n} R.Event\n\ninstance R.HasEvent {n} where\n  toEvent ({n} e) = e\n\ninstance R.FromEvent {n} where\n  fromEvent = {n}\n\n"
        );
        let mut seen: Vec<String> = Vec::new();
        for (f, k) in fields.iter() {
            let id = hs_id(&format!("{prefix}_{f}"));
            let id = if id.ends_with('\'') {
                format!("{prefix}{}", upper_first(&snake_to_camel(f)))
            } else {
                id
            };
            let id = if id.is_empty() {
                format!("{prefix}Field")
            } else {
                id
            };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            let t = hs_type(*k);
            let get = if *k == ArgKind::Nil {
                "R.getField e".to_string()
            } else {
                format!("{} <$> R.getField e", hs_result(*k))
            };
            s += &format!(
                "-- | The @{f}@ field.\n{id} :: {n} -> IO ({t})\n{id} ({n} e) = {get} \"{f}\"\n\n-- | Sets the @{f}@ field.\n{} :: {n} -> {t} -> IO ()\n{} ({n} e) v = R.setField e \"{f}\" ({})\n\n",
                hs_setter(&id),
                hs_setter(&id),
                hs_value("v", *k, "R.compApp (R.eventSender e)")
            );
        }
    }
    s
}

fn hs_canvas_module() -> String {
    let mut s = String::from(
        "-- Generated by ccl-bindgen from CCL's reflection: do not edit.\n\n-- | The canvas of a paint-time event (@OnPaint@, @OnDrawItem@...): a pen, a brush, a font; figures, text,\n-- images.  @Canvas.fromArgs args@ in the handler of a paint event.\nmodule Ccl.Canvas where\n\nimport qualified Ccl as R\n\nnewtype Canvas = Canvas R.Event\n\n-- | The canvas of a paint-time event's arguments.\nfromArgs :: R.HasEvent a => a -> Canvas\nfromArgs = Canvas . R.toEvent\n\n",
    );
    let mut seen: Vec<String> = vec!["fromArgs".into()];
    for m in ccl_core::methods::CANVAS {
        let sig = MethodSig {
            name: m.name,
            params: m.params.to_vec(),
            ret: m.ret,
        };
        let id = hs_id(m.name);
        if seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        s += &hs_method(
            &id,
            "Canvas",
            "(Canvas e)",
            "R.canvasCall e",
            "R.compApp (R.eventSender e)",
            &sig,
        );
    }
    s
}

fn hs_class(c: &ClassInfo, enums: &HsEnums) -> String {
    let n = &c.name;
    let mut body = String::new();
    let mut used: Vec<String> = vec![
        "register".into(),
        "c_register".into(),
        n.to_ascii_lowercase(),
    ];
    let mut enum_types: Vec<String> = Vec::new();
    let mut args_used: Vec<String> = Vec::new();
    let method_ids: Vec<String> = c.methods.iter().map(|m| hs_id(m.name)).collect();
    for (p, k) in &c.props {
        let enum_ty = (*k == PropKind::Ident)
            .then(|| enums.of.get(&(n.clone(), p.to_ascii_lowercase())).cloned())
            .flatten();
        let Some(t) = ty_of(*k).or(enum_ty.as_ref().map(|_| Ty::Text)) else {
            continue;
        };
        let id = hs_id(p);
        let set_id = hs_setter(&id);
        if used.contains(&id)
            || used.contains(&set_id)
            || method_ids.contains(&id)
            || method_ids.contains(&set_id)
        {
            continue;
        }
        used.push(id.clone());
        used.push(set_id.clone());
        let (ty, get, set) = match (&enum_ty, t) {
            (Some(e), _) => {
                if !enum_types.contains(e) {
                    enum_types.push(e.clone());
                }
                (e.as_str(), "getIdent", "setIdent")
            }
            (None, Ty::Bool) => ("Bool", "getBool", "setBool"),
            (None, Ty::Int) => ("Int", "getInt", "setInt"),
            (None, Ty::Float) => ("Double", "getFloat", "setFloat"),
            (None, Ty::Text) => ("String", "getStr", "setStr"),
        };
        body += &format!(
            "-- | The @{p}@ property.\n{id} :: {n} -> IO {ty}\n{id} ({n} c) = R.{get} c \"{p}\"\n\n-- | Sets the @{p}@ property.\n{set_id} :: {n} -> {ty} -> IO ()\n{set_id} ({n} c) = R.{set} c \"{p}\"\n\n"
        );
    }
    for m in &c.methods {
        let id = hs_id(m.name);
        if used.contains(&id) {
            continue;
        }
        used.push(id.clone());
        body += &hs_method(
            &id,
            n,
            &format!("({n} c)"),
            "R.callMethod c",
            "R.compApp c",
            m,
        );
    }
    for (e, ty, paint) in &c.events {
        let id = hs_id(e);
        if used.contains(&id) {
            continue;
        }
        used.push(id.clone());
        let kind = if *paint {
            " (paint-time: @Canvas.fromArgs@ draws)"
        } else {
            ""
        };
        if *ty == "()" {
            body += &format!(
                "-- | Binds a handler to @{e}@.\n{id} :: {n} -> IO () -> IO ()\n{id} ({n} c) h = R.bindEvent c \"{e}\" (\\_ -> h)\n\n"
            );
        } else if let Some(a) = declared_args(ty) {
            if !args_used.contains(&a) {
                args_used.push(a.clone());
            }
            body += &format!(
                "-- | Binds a handler to @{e}@ ({ty}){kind}.\n{id} :: {n} -> ({a} -> IO ()) -> IO ()\n{id} ({n} c) h = R.bindEvent c \"{e}\" (h . R.fromEvent)\n\n"
            );
        } else {
            body += &format!(
                "-- | Binds a handler to @{e}@ ({ty}, arguments by name: 'R.getField').\n{id} :: {n} -> (R.Event -> IO ()) -> IO ()\n{id} ({n} c) h = R.bindEvent c \"{e}\" h\n\n"
            );
        }
    }
    let register = if c.package {
        "ccl_register_packages".to_string()
    } else {
        format!("ccl_register_{n}")
    };
    let mut s = format!(
        "-- Generated by ccl-bindgen from CCL's reflection: do not edit.\n\n-- | The @{n}@ class{}: a getter and a setter per property, a function per method, @onX@ per event.\nmodule Ccl.{n} where\n\nimport Foreign.C.Types (CInt (..))\nimport Foreign.Ptr (Ptr)\nimport qualified Ccl as R\n",
        if c.package {
            " (of a component package)"
        } else {
            ""
        }
    );
    if !args_used.is_empty() {
        s += &format!("import Ccl.Args ({})\n", args_used.join(", "));
    }
    if !enum_types.is_empty() {
        s += &format!("import Ccl.Enums ({})\n", enum_types.join(", "));
    }
    s += &format!(
        "\nforeign import ccall \"{register}\" c_register :: Ptr R.AppRaw -> IO CInt\n\n-- | A @{n}@ of a running app.\nnewtype {n} = {n} R.Component deriving (Eq, Show)\n\ninstance R.IsComponent {n} where\n  toComponent ({n} c) = c\n  fromComponent = {n}\n\n-- | Registers the class with an app (and so links it into the program).\nregister :: R.App -> IO ()\nregister (R.App a) = R.check =<< c_register a\n\n"
    );
    s + &body
}

/// The generated files of the Haskell package: (name, text).
fn haskell(app: &App, infos: &[ClassInfo]) -> Vec<(String, String)> {
    let enums = hs_enums(app, infos);
    let mut files = vec![
        ("Ccl/Args.hs".to_string(), hs_args_module()),
        ("Ccl/Canvas.hs".to_string(), hs_canvas_module()),
        ("Ccl/Enums.hs".to_string(), hs_enums_module(&enums)),
    ];
    for c in infos {
        files.push((format!("Ccl/{}.hs", c.name), hs_class(c, &enums)));
    }
    let mut modules: Vec<String> = files
        .iter()
        .map(|(n, _)| n.trim_end_matches(".hs").replace('/', "."))
        .collect();
    modules.sort();
    files.push(("modules.txt".into(), modules.join("\n") + "\n"));
    files
}

/// The files one after another, each after a `-- ==== file NAME ====` line.
fn haskell_concat(files: &[(String, String)]) -> String {
    files
        .iter()
        .map(|(n, t)| format!("-- ==== file {n} ====\n{t}"))
        .collect()
}

/// Writes `files` into `dir`; the generated modules of an earlier run that are no longer made are removed.
fn haskell_write(dir: &std::path::Path, files: &[(String, String)]) {
    let sub = dir.join("Ccl");
    std::fs::create_dir_all(&sub).expect("create the output folder");
    for e in std::fs::read_dir(&sub)
        .expect("read the output folder")
        .flatten()
    {
        let n = format!("Ccl/{}", e.file_name().to_string_lossy());
        if n.ends_with(".hs")
            && !files.iter().any(|(f, _)| *f == n)
            && std::fs::read_to_string(e.path())
                .is_ok_and(|t| t.starts_with("-- Generated by ccl-bindgen"))
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
    for (n, t) in files {
        if std::fs::read_to_string(dir.join(n)).ok().as_deref() != Some(t.as_str()) {
            std::fs::write(dir.join(n), t).expect("write a file");
        }
    }
}

// ---------------------------------------------------------------------------
// Python: `ccl-bindgen classes python [Class,Class,...]` writes `ccl/classes.py`
// (bindings/python): a class per CCL class with typed properties (Python
// properties under CCL's own names), a method per CCL method and a settable
// `OnX` property (and `on_x` alias) per event, over `ccl._core` (ctypes).
// ---------------------------------------------------------------------------

/// The classes written when none are named.
const PY_CORE: &[&str] = &[
    "Form",
    "Button",
    "Label",
    "Edit",
    "CheckBox",
    "RadioButton",
    "Memo",
    "ListBox",
    "ComboBox",
    "Panel",
    "GroupBox",
    "ProgressBar",
    "Timer",
];

const PY_KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield", "self",
];

fn py_param(name: &str) -> String {
    let c = snake_to_camel(name);
    if PY_KEYWORDS.contains(&c.as_str()) {
        format!("{c}_")
    } else {
        c
    }
}

fn py_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Nil => "None",
        ArgKind::Bool => "bool",
        ArgKind::Int => "int",
        ArgKind::Float => "float",
        ArgKind::Str => "str",
        ArgKind::Color => "int",
        ArgKind::Ref => "Component | None",
        ArgKind::List => "list[str]",
        ArgKind::Rect => "tuple[int, int, int, int]",
        ArgKind::Point => "tuple[int, int]",
    }
}

fn py_param_type(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Color => "int | str",
        ArgKind::List => "Sequence[str]",
        _ => py_type(k),
    }
}

/// `OnKeyDown` -> `on_key_down`, `HTMLText` -> `html_text`.
fn py_snake(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, ch) in c.iter().enumerate() {
        if ch.is_ascii_uppercase() {
            let prev_lower = i > 0 && (c[i - 1].is_ascii_lowercase() || c[i - 1].is_ascii_digit());
            let acronym_end = i > 0
                && c[i - 1].is_ascii_uppercase()
                && c.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev_lower || acronym_end {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(*ch);
        }
    }
    out
}

fn python(infos: &[ClassInfo], only: &[String]) -> String {
    let mut s = String::from(
        "\"\"\"Generated by ccl-bindgen (`ccl-bindgen classes python`) from CCL's reflection: do not edit.\n\nA class per CCL component class: typed properties (CCL's names: `Caption`, `Enabled`), its methods, and an\nevent property per event (`OnClick`, also `on_click`) taking a function `f(sender)` or `f(sender, args)`.\n\"\"\"\n\nfrom __future__ import annotations\n\nfrom collections.abc import Callable, Sequence\n\nfrom ._core import Color, Component, EventArgs\n\n__all__ = [",
    );
    let chosen: Vec<&ClassInfo> = infos
        .iter()
        .filter(|c| {
            if only.is_empty() {
                PY_CORE.contains(&c.name.as_str())
            } else {
                only.iter().any(|o| o.eq_ignore_ascii_case(&c.name))
            }
        })
        .collect();
    s += &chosen
        .iter()
        .map(|c| format!("\"{}\"", c.name))
        .collect::<Vec<_>>()
        .join(", ");
    s += "]\n";
    for c in chosen {
        let n = &c.name;
        s += &format!(
            "\n\nclass {n}(Component):\n    \"\"\"CCL's `{n}`.\"\"\"\n\n    _CLASS = \"{n}\"\n"
        );
        let method_ids: Vec<&str> = c.methods.iter().map(|m| m.name).collect();
        for (p, k) in &c.props {
            let Some(t) = ty_of(*k) else { continue };
            if matches!(p.as_str(), "Name" | "ClassName" | "DesignInfo")
                || method_ids.contains(&p.as_str())
                || PY_KEYWORDS.contains(&p.as_str())
            {
                continue;
            }
            let (ty, get, set) = match t {
                Ty::Bool => (
                    "bool",
                    format!("self._get_bool(\"{p}\")"),
                    "self._set_bool(\"{p}\", value)",
                ),
                Ty::Int => (
                    "int",
                    format!("self._get_int(\"{p}\")"),
                    "self._set_int(\"{p}\", value)",
                ),
                Ty::Float => (
                    "float",
                    format!("float(self._get_str(\"{p}\") or 0)"),
                    "self._set_str(\"{p}\", repr(float(value)))",
                ),
                Ty::Text => (
                    "str",
                    format!("self._get_str(\"{p}\")"),
                    "self._set_str(\"{p}\", value)",
                ),
            };
            let set = set.replace("{p}", p);
            s += &format!(
                "\n    @property\n    def {p}(self) -> {ty}:\n        return {get}\n\n    @{p}.setter\n    def {p}(self, value: {ty}) -> None:\n        {set}\n"
            );
        }
        for m in c
            .methods
            .iter()
            .filter(|m| !matches!(m.name, "Name" | "ClassName"))
        {
            let mut params = String::from("self");
            let mut vals = Vec::new();
            for (p, k) in &m.params {
                let pn = py_param(p);
                params += &format!(", {pn}: {}", py_param_type(*k));
                vals.push(if *k == ArgKind::Color {
                    format!("Color({pn})")
                } else {
                    pn
                });
            }
            let args = if vals.is_empty() {
                String::new()
            } else {
                format!(", {}", vals.join(", "))
            };
            let ret = py_type(m.ret);
            let call = if m.ret == ArgKind::Nil {
                format!(
                    "        self._call(\"{}\"{args})
",
                    m.name
                )
            } else {
                format!(
                    "        return self._call(\"{}\"{args})
",
                    m.name
                )
            };
            s += &format!(
                "
    def {}({params}) -> {ret}:
{call}",
                m.name
            );
        }
        for (e, ty, _) in &c.events {
            let has_args = declared_args(ty).is_some() || args_name(ty).is_some();
            let sig = if has_args {
                format!("Callable[[{n}, EventArgs], None]")
            } else {
                format!("Callable[[{n}], None]")
            };
            let alias = py_snake(e);
            s += &format!(
                "\n    @property\n    def {e}(self) -> {sig} | None:\n        return self._handler(\"{e}\") \n\n    @{e}.setter\n    def {e}(self, handler: {sig} | None) -> None:\n        self._bind_event(\"{e}\", handler, {})\n\n    {alias} = {e}\n",
                if has_args { "True" } else { "False" }
            );
        }
    }
    s
}

/// Module files the OCaml and Haskell bindings write or keep by hand (compared without case).
fn reserved_module_clash(lang: &str, names: &[String]) -> Option<(String, &'static str)> {
    let reserved: &[&'static str] = match lang {
        "ocaml" => &[
            "app",
            "args",
            "canvas",
            "component",
            "consts",
            "event",
            "value",
        ],
        _ => &["args", "canvas", "enums"],
    };
    names.iter().find_map(|n| {
        reserved
            .iter()
            .find(|r| r.eq_ignore_ascii_case(n))
            .map(|r| (n.clone(), *r))
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["classes", lang, rest @ ..] => {
            let mut infos: Vec<ClassInfo> = classes()
                .iter()
                .filter_map(|n| class_info(&app, n))
                .collect();
            // The packages' classes: those their registration adds.
            let before: Vec<String> = app
                .classes
                .names()
                .iter()
                .map(|n| n.to_ascii_lowercase())
                .collect();
            register_packages(&mut app.classes);
            let mut added: Vec<String> = app
                .classes
                .names()
                .iter()
                .filter(|n| !before.contains(&n.to_ascii_lowercase()))
                .cloned()
                .collect();
            added.sort();
            added.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            for n in added {
                if !infos.iter().any(|c| c.name.eq_ignore_ascii_case(&n))
                    && let Some(mut c) = class_info(&app, &n)
                {
                    c.package = true;
                    infos.push(c);
                }
            }
            if *lang == "python" {
                let only: Vec<String> = rest
                    .first()
                    .map(|r| r.split(',').map(str::to_string).collect())
                    .unwrap_or_default();
                print!("{}", python(&infos, &only));
                return;
            }
            if matches!(*lang, "ocaml" | "haskell") {
                // LANG-25: a class must not take the name of a hand-written module.
                let names: Vec<String> = infos.iter().map(|c| c.name.to_string()).collect();
                if let Some((class, file)) = reserved_module_clash(lang, &names) {
                    eprintln!(
                        "ccl-bindgen: class '{class}' collides with the binding's own module '{file}'"
                    );
                    std::process::exit(2);
                }
            }
            if *lang == "ocaml" {
                let files = ocaml(&infos);
                match rest.first() {
                    Some(dir) => ocaml_write(std::path::Path::new(dir), &files),
                    None => print!("{}", ocaml_concat(&files)),
                }
                return;
            }
            if *lang == "haskell" {
                let files = haskell(&app, &infos);
                match rest.first() {
                    Some(dir) => haskell_write(std::path::Path::new(dir), &files),
                    None => print!("{}", haskell_concat(&files)),
                }
                return;
            }
            print!(
                "{}",
                match *lang {
                    "zig" => zig(&infos),
                    "go" => go(&infos),
                    "craw" => craw(&app, &infos),
                    "nim" => nim(&infos),
                    other => {
                        eprintln!("ccl-bindgen: unknown language '{other}'");
                        std::process::exit(2);
                    }
                }
            );
        }
        ["form", "zig", path] => print!("{}", zig_form(&mut app, path)),
        _ => {
            eprintln!(
                "usage: ccl-bindgen classes nim|zig|go|craw|python|ocaml|haskell [DIR] | form zig FILE.rfm"
            );
            std::process::exit(2);
        }
    }
}

// ---------------------------------------------------------------------------
// Craw: `ccl-bindgen classes craw` writes the component package classes as
// Craw declarations (the generated region of Craw's lib/charts.craw): a
// `component` per class with typed `published property` lines, events and
// method wrappers, and a class per collection (`Series`) and nested object
// (`LeftAxis`) of those classes.
// ---------------------------------------------------------------------------

/// `LiveWindow` -> `live_window`, `XAxis` -> `x_axis`, `Y2Field` -> `y2_field`.
fn craw_snake(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, ch) in c.iter().enumerate() {
        if ch.is_ascii_uppercase() {
            let prev_lower = i > 0 && (c[i - 1].is_ascii_lowercase() || c[i - 1].is_ascii_digit());
            let acronym_end = i > 0
                && c[i - 1].is_ascii_uppercase()
                && c.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev_lower || acronym_end {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(*ch);
        }
    }
    out
}

/// A CCL identifier as Craw writes it: `lpRight` -> `right`.
fn craw_ident(lit: &str) -> String {
    let n = lit.chars().take_while(|c| c.is_ascii_lowercase()).count();
    if n >= 1
        && n < lit.len()
        && lit[n..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
    {
        craw_snake(&lit[n..])
    } else {
        craw_snake(lit)
    }
}

fn craw_default(v: Option<ccl_core::reflect::Value>, kind: PropKind) -> String {
    use ccl_core::reflect::Value;
    match v {
        Some(Value::Bool(b)) => {
            if b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Float(f)) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{f:.1}")
            } else {
                f.to_string()
            }
        }
        Some(Value::Str(s)) => format!("{s:?}"),
        Some(Value::Ident(s)) => format!("{:?}", craw_ident(&s)),
        _ => match kind {
            PropKind::Bool => "False".into(),
            PropKind::Int => "0".into(),
            PropKind::Float => "0.0".into(),
            PropKind::Strings => "[]".into(),
            PropKind::Ref => "None".into(),
            _ => "\"\"".into(),
        },
    }
}

/// `name` of a collection property as its item class (`Panes` -> `Pane`).
fn craw_item_class(name: &str) -> String {
    if name == "Series" {
        "Series".into()
    } else {
        name.strip_suffix('s').unwrap_or(name).to_string()
    }
}

/// The properties of an item or nested object as `published property` lines,
/// nested objects flattened (`range_min`); (craw name, CCL path, kind, default).
/// One craw property row: (craw name, CCL path, kind, default).
type CrawProp = (String, String, PropKind, String);

fn craw_item_props(obj: &dyn ccl_core::reflect::Reflect, prefix: &str, out: &mut Vec<CrawProp>) {
    for p in obj.prop_list() {
        match p.kind {
            PropKind::Object => {
                if let Some(sub) = obj.sub_object(p.name) {
                    craw_item_props(sub, &format!("{prefix}{}.", p.name), out);
                }
            }
            PropKind::Collection | PropKind::Event | PropKind::Picture => {}
            k => out.push((
                craw_snake(&format!("{}{}", prefix.replace('.', "_"), p.name)),
                format!("{prefix}{}", p.name),
                k,
                craw_default(obj.get_prop(p.name), k),
            )),
        }
    }
}

fn craw(app: &App, infos: &[ClassInfo]) -> String {
    use ccl_core::reflect::Value;
    // What every control has already (ui.craw's Control): the properties a
    // few core classes share.
    let common: std::collections::HashSet<String> = {
        let mut sets = ["Label", "Panel", "Edit"]
            .iter()
            .filter_map(|n| app.classes.construct(n))
            .map(|c| {
                c.prop_list()
                    .iter()
                    .map(|p| p.name.to_ascii_lowercase())
                    .collect::<std::collections::HashSet<_>>()
            });
        let first = sets.next().unwrap_or_default();
        sets.fold(first, |a, b| a.intersection(&b).cloned().collect())
    };
    let mut all_args = ccl_core::methods::args_types();
    all_args.extend(ccl_core::methods::package_args_types());
    // What lib/ui.craw's Control already declares, and what every control of
    // CCL has (the events and methods of Label, Panel and Edit in common).
    let common_events: std::collections::HashSet<String> = {
        let mut sets = ["Label", "Panel", "Edit"]
            .iter()
            .filter_map(|n| infos.iter().find(|i| i.name == *n))
            .map(|i| {
                i.events
                    .iter()
                    .map(|e| e.0.to_ascii_lowercase())
                    .collect::<std::collections::HashSet<_>>()
            });
        let first = sets.next().unwrap_or_default();
        sets.fold(first, |a, b| a.intersection(&b).cloned().collect())
    };
    let common_methods: std::collections::HashSet<String> = {
        let mut sets = ["Label", "Panel", "Edit"]
            .iter()
            .filter_map(|n| infos.iter().find(|i| i.name == *n))
            .map(|i| {
                i.methods
                    .iter()
                    .map(|m| m.name.to_ascii_lowercase())
                    .collect::<std::collections::HashSet<_>>()
            });
        let first = sets.next().unwrap_or_default();
        sets.fold(first, |a, b| a.intersection(&b).cloned().collect())
    };
    let mut s = String::from(
        "# ---- generated by `ccl-bindgen classes craw` from the package's reflection: do not edit ----\n",
    );
    let mut items: Vec<(String, Vec<CrawProp>)> = Vec::new();
    let mut event_args: Vec<(String, Vec<String>)> = Vec::new();
    for info in infos.iter().filter(|i| i.package) {
        let Some(mut c) = app.classes.construct(&info.name) else {
            continue;
        };
        let is_control = c.as_control().is_some();
        let base = if is_control { "Control" } else { "Component" };
        s += &format!(
            "\ncomponent {}Base extends {base}:\n    def _ccl(self):\n        return \"{}\"\n",
            info.name, info.name
        );
        if is_control {
            for (n, d) in [("Width", "width"), ("Height", "height")] {
                if let Some(Value::Int(v)) = c.get_prop(n) {
                    s += &format!("    published property {d} = {v}\n");
                }
            }
        }
        for (name, kind) in &info.props {
            if common.contains(&name.to_ascii_lowercase())
                || matches!(
                    *kind,
                    PropKind::Object | PropKind::Collection | PropKind::Event | PropKind::Picture
                )
            {
                continue;
            }
            s += &format!(
                "    published property {} = {}\n",
                craw_snake(name),
                craw_default(c.get_prop(name), *kind)
            );
        }
        for (ev, ty, _) in &info.events {
            let short = ev.strip_prefix("On").unwrap_or(ev);
            if common_events.contains(&ev.to_ascii_lowercase()) {
                continue;
            }
            let tail = ty.rsplit("::").next().unwrap_or(ty);
            let fields: Vec<String> = all_args
                .iter()
                .filter(|(t, _)| t.rsplit("::").next() == Some(tail))
                .flat_map(|(_, f)| f.iter().map(|(n, _)| craw_snake(n)))
                .collect();
            s += &format!(
                "    event {short}({})\n",
                std::iter::once("sender".to_string())
                    .chain(fields.iter().cloned())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if !fields.is_empty() {
                event_args.push((short.to_string(), fields));
            }
        }
        let own: Vec<&MethodSig> = info
            .methods
            .iter()
            .filter(|m| {
                !common_method(m.name)
                    && !(is_control && common_methods.contains(&m.name.to_ascii_lowercase()))
            })
            .collect();
        for m in own {
            let params: Vec<String> = m.params.iter().map(|(n, _)| craw_snake(n)).collect();
            let sig = std::iter::once("self".to_string())
                .chain(params.iter().cloned())
                .collect::<Vec<_>>()
                .join(", ");
            let sig_doc = m
                .params
                .iter()
                .map(|(n, k)| format!("{}: {}", craw_snake(n), k.name()))
                .collect::<Vec<_>>()
                .join(", ");
            s += &format!(
                "    def {}({sig}):\n        # {}({sig_doc}) -> {}\n        return self.call(\"{}\", [{}])\n",
                craw_snake(m.name),
                m.name,
                m.ret.name(),
                m.name,
                params.join(", ")
            );
        }
        // Collections and nested objects of the class become item classes.
        for p in c.prop_list() {
            match p.kind {
                PropKind::Collection => {
                    if c.set_prop(p.name, Value::Items(vec![Vec::new()])).is_ok()
                        && let Some(item) = c.collection_item(p.name, 0)
                    {
                        let mut props = Vec::new();
                        craw_item_props(item, "", &mut props);
                        items.push((craw_item_class(p.name), props));
                    }
                }
                PropKind::Object if p.name.ends_with("Axis") => {
                    if let Some(sub) = c.sub_object(p.name) {
                        let mut props = Vec::new();
                        craw_item_props(sub, "", &mut props);
                        items.push(("Axis".to_string(), props));
                    }
                }
                _ => {}
            }
        }
    }
    let mut done = std::collections::HashSet::new();
    for (class, props) in items {
        if !done.insert(class.clone()) {
            continue;
        }
        s += &format!(
            "\ncomponent {class}Base extends ItemBase:\n    _paths = {{{}}}\n",
            props
                .iter()
                .filter(|(n, p, ..)| craw_snake(p) != *n || p.contains('.'))
                .map(|(n, p, ..)| format!("{n:?}: {p:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (n, _, _, d) in &props {
            s += &format!("    published property {n} = {d}\n");
        }
    }
    event_args.sort();
    event_args.dedup();
    s += "\n";
    for (ev, fields) in event_args {
        s += &format!(
            "ui.register_event_args({ev:?}, [{}])\n",
            fields
                .iter()
                .map(|f| format!("{f:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    s += "# ---- end of the generated region ----\n";
    s
}

/// The methods every component has (the shared tables), not the class's own.
fn common_method(name: &str) -> bool {
    [
        "ClassName",
        "Owner",
        "ComponentCount",
        "Components",
        "FindComponent",
        "Free",
        "Show",
        "Hide",
        "SetBounds",
        "BoundsRect",
        "ClientRect",
        "Parent",
        "ControlCount",
        "Controls",
        "SetFocus",
        "Focused",
        "Invalidate",
        "Repaint",
        "Update",
        "BringToFront",
        "SendToBack",
        "ScreenToClient",
        "ClientToScreen",
        "CanFocus",
        "Close",
    ]
    .iter()
    .any(|n| n.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_class_takes_a_reserved_module_name() {
        // LANG-25
        let app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let names: Vec<String> = classes()
            .iter()
            .filter_map(|n| class_info(&app, n))
            .map(|c| c.name.to_string())
            .collect();
        for lang in ["ocaml", "haskell"] {
            assert_eq!(reserved_module_clash(lang, &names), None);
        }
        assert!(reserved_module_clash("ocaml", &["Canvas".to_string()]).is_some());
    }

    /// Button and its stubs are shared by every backend. Compare the actual per-class
    /// output on Linux too, while the full Windows snapshot covers WebView2.
    #[test]
    fn portable_button_bindings_match_the_checked_in_modules() {
        let app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let infos: Vec<_> = classes()
            .iter()
            .filter_map(|name| class_info(&app, name))
            .collect();
        let bindings = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for (generated, directory, names) in [
            (
                ocaml(&infos),
                "ocaml/ccl",
                &["Button.ml", "Button_stubs.c"][..],
            ),
            (haskell(&app, &infos), "haskell", &["Ccl/Button.hs"][..]),
        ] {
            for &name in names {
                let contents = &generated
                    .iter()
                    .find(|(path, _)| path == name)
                    .expect(name)
                    .1;
                assert_eq!(
                    contents,
                    &std::fs::read_to_string(bindings.join(directory).join(name)).unwrap(),
                    "{name}"
                );
            }
        }
    }

    /// The OCaml bindings checked in beside the hand-written core (`bindings/ocaml/ccl`) are what the generator makes now.
    /// `CCL_BLESS=1 cargo test --bin ccl-bindgen` writes them again.
    #[test]
    #[cfg_attr(
        not(windows),
        ignore = "the checked-in bindings are generated on Windows, whose classes differ (WebView2's URL, HTML...)"
    )]
    fn the_ocaml_bindings_are_regenerated_exactly() {
        let app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let infos: Vec<ClassInfo> = classes()
            .iter()
            .filter_map(|n| class_info(&app, n))
            .collect();
        let files = ocaml(&infos);
        assert!(
            files.iter().any(|(n, _)| n == "Button.ml")
                && files.iter().any(|(n, _)| n == "Button_stubs.c")
                && files.iter().any(|(n, _)| n == "args.ml")
        );
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ocaml")
            .join("ccl");
        if std::env::var_os("CCL_BLESS").is_some() {
            ocaml_write(&dir, &files);
        }
        let mut stale = Vec::new();
        for (n, t) in &files {
            match std::fs::read_to_string(dir.join(n)) {
                Ok(have) if have == *t => {}
                Ok(_) => stale.push(format!("{n} differs")),
                Err(_) => stale.push(format!("{n} is missing")),
            }
        }
        // No generated file of an older generator is left over.
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let generated = (n.ends_with("_stubs.c") && n != "ccl_stubs.c")
                || (n.ends_with(".ml")
                    && std::fs::read_to_string(e.path())
                        .is_ok_and(|t| t.starts_with("(* Generated by ccl-bindgen")));
            if generated && !files.iter().any(|(f, _)| *f == n) {
                stale.push(format!("{n} is no longer generated"));
            }
        }
        assert!(
            stale.is_empty(),
            "the generated OCaml bindings are out of date (CCL_BLESS=1 cargo test --bin ccl-bindgen): {stale:?}"
        );
    }

    #[test]
    fn ocaml_names_follow_the_conventions() {
        assert_eq!(ml_snake("ClientWidth"), "client_width");
        assert_eq!(ml_snake("HTMLText"), "html_text");
        assert_eq!(ml_snake("OnClick"), "on_click");
        assert_eq!(ml_snake("can_close"), "can_close");
        assert_eq!(ml_id("Type"), "type_");
        assert_eq!(ml_id("Object"), "object_");
        assert_eq!(ml_ctor("taLeftJustify"), "TaLeftJustify");
        assert_eq!(ml_ctor("3d"), "V3d");
        let (ty, text) = ml_enum("Align", &["alNone".into(), "alClient".into()]).unwrap();
        assert_eq!(ty, "align");
        assert!(
            text.contains("| AlClient -> \"alClient\"") && text.contains("| \"alNone\" -> AlNone")
        );
        assert!(
            ml_enum("X", &["a_b".into(), "aB".into(), "a_b".into()]).is_none(),
            "duplicate constructors"
        );
    }
}

#[cfg(test)]
mod haskell_golden_tests {
    use super::*;

    fn generated() -> Vec<(String, String)> {
        let app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let infos: Vec<ClassInfo> = classes()
            .iter()
            .filter_map(|n| class_info(&app, n))
            .collect();
        haskell(&app, &infos)
    }

    /// bindings/haskell/Ccl and modules.txt are what the generator writes now (regenerate with
    /// `ccl-bindgen classes haskell bindings/haskell`).
    #[test]
    #[cfg_attr(
        not(windows),
        ignore = "the checked-in bindings are generated on Windows, whose classes differ (WebView2's URL, HTML...)"
    )]
    fn the_checked_in_haskell_modules_are_what_the_generator_writes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("haskell");
        let files = generated();
        for (n, t) in &files {
            let have = std::fs::read_to_string(dir.join(n)).unwrap_or_else(|e| {
                panic!("{n}: {e}; run `ccl-bindgen classes haskell bindings/haskell`")
            });
            assert!(
                have == *t,
                "{n} is stale: run `ccl-bindgen classes haskell bindings/haskell`"
            );
        }
        // Nothing generated is left over from a class that no longer exists.
        for e in std::fs::read_dir(dir.join("Ccl")).unwrap().flatten() {
            let n = format!("Ccl/{}", e.file_name().to_string_lossy());
            assert!(
                files.iter().any(|(f, _)| *f == n),
                "{n} is not generated any more"
            );
        }
    }

    #[test]
    fn every_class_has_a_module_with_its_register_function_and_events() {
        let files = generated();
        let get = |n: &str| {
            files
                .iter()
                .find(|(f, _)| f == n)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| panic!("no {n}"))
        };
        let app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let names: Vec<&str> = classes()
            .into_iter()
            .filter(|n| class_info(&app, n).is_some())
            .collect();
        assert!(names.len() > 80, "{}", names.len());
        for c in names {
            let m = get(&format!("Ccl/{c}.hs"));
            assert!(
                m.contains(&format!("module Ccl.{c} where"))
                    && m.contains(&format!("foreign import ccall \"ccl_register_{c}\""))
                    && m.contains(&format!("newtype {c} = {c} R.Component")),
                "{c}"
            );
        }
        let button = get("Ccl/Button.hs");
        assert!(
            button.contains(
                "caption :: Button -> IO String\ncaption (Button c) = R.getStr c \"Caption\""
            ),
            "{button}"
        );
        assert!(
            button.contains("setCaption :: Button -> String -> IO ()")
                && button.contains("onClick :: Button -> IO () -> IO ()"),
            "{button}"
        );
        assert!(
            button.contains("onKeyDown :: Button -> (KeyArgs -> IO ()) -> IO ()")
                && button.contains("align :: Button -> IO Align"),
            "{button}"
        );
        let enums = get("Ccl/Enums.hs");
        assert!(
            enums.contains("data Align = AlNone | AlTop")
                && enums.contains("identNames _ = [\"alNone\", \"alTop\""),
            "{enums}"
        );
        let args = get("Ccl/Args.hs");
        assert!(
            args.contains("newtype KeyArgs = KeyArgs R.Event")
                && args.contains("keyKey :: KeyArgs -> IO (Int)")
                && args.contains("setKeyKey"),
            "{args}"
        );
        assert!(get("Ccl/Canvas.hs").contains("fillRect :: Canvas -> R.Rect -> IO ()"));
        let modules = get("modules.txt");
        assert!(
            modules.lines().any(|l| l == "Ccl.Button") && modules.lines().any(|l| l == "Ccl.Enums")
        );
    }

    #[test]
    fn names_avoid_haskell_keywords() {
        assert_eq!(hs_id("Type"), "type'");
        assert_eq!(hs_id("OnClick"), "onClick");
        assert_eq!(hs_id("HTMLText"), "htmlText");
        assert_eq!(hs_setter("type'"), "setType");
        assert_eq!(hs_con("alClient"), "AlClient");
    }
}

#[cfg(test)]
mod args_consistency_tests {
    use super::*;

    /// Every `*Args` type a binding's text names is one it defines (`defined`: how a definition reads), so a class
    /// file never refers to an argument type the Args module lacks.  `props`: identifiers that come from property
    /// names (`AppLifecycle.RestartArgs`, its `SetRestartArgs`), which only look like types.
    fn undefined(
        lang: &str,
        text: &str,
        props: &std::collections::BTreeSet<String>,
        defined: impl Fn(&str) -> Vec<String>,
    ) -> Vec<String> {
        let bytes = text.as_bytes();
        let (mut names, mut i) = (std::collections::BTreeSet::new(), 0);
        while i < bytes.len() {
            if bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let w = &text[start..i];
                if w.len() > 4
                    && w.ends_with("Args")
                    && w.as_bytes()[0].is_ascii_uppercase()
                    && w != "EventArgs"
                    && w != "CclArgs"
                    && !props.contains(w)
                    && !is_accessor(w)
                {
                    names.insert(w.to_string());
                }
            } else {
                i += 1;
            }
        }
        names
            .into_iter()
            .filter(|n| !defined(n).iter().any(|d| text.contains(d.as_str())))
            .map(|n| format!("{lang}: {n}"))
            .collect()
    }

    /// `SetX` / `GetX`: a setter or getter, not a type.
    fn is_accessor(w: &str) -> bool {
        ["Set", "Get"].iter().any(|p| {
            w.strip_prefix(p)
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))
        })
    }

    fn read_dir_text(dir: &std::path::Path, ext: &str) -> String {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == ext))
            .collect();
        files.sort();
        files
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// For each generated language, the checked-in files and a fresh generation: no event handler or class file
    /// names an argument type that is not defined (the regression: `Args.MarkdownLinkArgs` missing from `args.ml`).
    #[test]
    fn every_args_type_a_binding_names_is_defined_in_every_language() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut app = App::new(Box::new(ccl_core::widgetset::NoGui::new()));
        let infos: Vec<ClassInfo> = classes()
            .iter()
            .filter_map(|n| class_info(&app, n))
            .collect();
        let fresh_ocaml = ocaml(&infos)
            .iter()
            .filter(|(n, _)| n.ends_with(".ml"))
            .map(|(_, t)| t.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let fresh_hs = haskell(&app, &infos)
            .iter()
            .filter(|(n, _)| n.ends_with(".hs"))
            .map(|(_, t)| t.clone())
            .collect::<Vec<_>>()
            .join("\n");
        // Identifiers that only look like argument types: properties, enumeration constants as OCaml and Haskell
        // spell them (`mkProcArgs` -> `MkProcArgs`), and accessors (`SetRestartArgs`, Go's `CmdLineArgs.SetArgs`).
        let mut props: std::collections::BTreeSet<String> = infos
            .iter()
            .flat_map(|c| c.props.iter())
            .map(|(p, _)| p.clone())
            .collect();
        let upper = |s: &str| {
            s.chars()
                .next()
                .map(|c| {
                    c.to_uppercase()
                        .chain(s.chars().skip(1))
                        .collect::<String>()
                })
                .unwrap_or_default()
        };
        props.extend(
            infos
                .iter()
                .flat_map(|c| c.enums.iter())
                .flat_map(|(_, ids)| ids.iter())
                .map(|id| upper(id)),
        );
        let props = props;
        let _ = &mut app;
        let nim_def = |n: &str| vec![format!("  {n}* = object")];
        let zig_def = |n: &str| vec![format!("pub const {n} = ")];
        let go_def = |n: &str| vec![format!("type {n} ")];
        let ml_def = |n: &str| vec![format!("module {n} = ")];
        let hs_def = |n: &str| vec![format!("newtype {n} ")];
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let mut bad = Vec::new();
        bad.extend(undefined("nim (generated)", &nim(&infos), &props, nim_def));
        bad.extend(undefined(
            "nim (checked in)",
            &read("nim/ccl_classes.nim"),
            &props,
            nim_def,
        ));
        bad.extend(undefined(
            "nim (bindings/generated)",
            &read("generated/ccl_classes.nim"),
            &props,
            nim_def,
        ));
        bad.extend(undefined("zig (generated)", &zig(&infos), &props, zig_def));
        bad.extend(undefined(
            "zig (checked in)",
            &read("zig/ccl/ccl_classes.zig"),
            &props,
            zig_def,
        ));
        bad.extend(undefined(
            "zig (bindings/generated)",
            &read("generated/ccl_classes.zig"),
            &props,
            zig_def,
        ));
        bad.extend(undefined("go (generated)", &go(&infos), &props, go_def));
        bad.extend(undefined(
            "go (checked in)",
            &read("go/ccl/classes.go"),
            &props,
            go_def,
        ));
        bad.extend(undefined("ocaml (generated)", &fresh_ocaml, &props, ml_def));
        bad.extend(undefined(
            "ocaml (checked in)",
            &read_dir_text(&root.join("ocaml").join("ccl"), "ml"),
            &props,
            ml_def,
        ));
        bad.extend(undefined("haskell (generated)", &fresh_hs, &props, hs_def));
        bad.extend(undefined(
            "haskell (checked in)",
            &read_dir_text(&root.join("haskell").join("Ccl"), "hs"),
            &props,
            hs_def,
        ));
        assert!(
            bad.is_empty(),
            "argument types named but not defined: {bad:?}"
        );
    }
}
