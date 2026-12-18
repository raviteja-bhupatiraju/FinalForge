//! The code model behind the UML views: the project's types, their
//! members, implementations, modules and the relations between them, read
//! from the source (the single source of truth) and refreshed as files
//! change.  Diagrams are views of it; their edits become code edits.
//!
//! The model is language neutral: a [`Frontend`] turns one language's
//! files into [`FileModel`]s (and knows how that language writes the code
//! the diagrams generate, see [`CodeGen`]); [`ProjectModel`] keeps them per
//! file and [`Model::resolve`] links names to types and derives the
//! relations (composition, aggregation, association, realization,
//! generalization, dependency) and the module dependencies.  Only the
//! Rust frontend ([`rust::RustFrontend`], tree-sitter based, so it works
//! without rust-analyzer) is the full one (it also writes code for the
//! diagrams' edits); every other language is read by a
//! [`symbols::SymbolFrontend`] (tree-sitter grammars of the editor, or a
//! line scanner for Craw and OCaml) that only supplies its extraction.

pub mod craw;
pub mod edits;
pub mod haskell;
pub mod langs;
pub mod macros;
pub mod nim;
pub mod ocaml;
pub mod rust;
pub mod symbols;
pub mod tree;
pub mod typeref;
pub mod zig;

#[cfg(test)]
mod lang_tests;
#[cfg(test)]
mod macro_tests;
#[cfg(test)]
mod symbol_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod uml_rust_tests;
#[cfg(test)]
mod uml_truth;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A place in a source text: 0-based line and column (in chars), as the
/// editor counts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Self {
        Pos { line, col }
    }
}

/// A piece of a source text: its line/column ends and byte offsets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
    pub start_byte: usize,
    pub end_byte: usize,
}

/// Who may see an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Visibility {
    Public,
    /// `pub(crate)`.
    Crate,
    /// `pub(super)`, `pub(in path)`, `pub(self)`.
    Restricted(String),
    #[default]
    Private,
}

impl Visibility {
    /// The UML visibility mark: `+` public, `#` protected, `~` package, `-` private.
    pub fn mark(&self) -> char {
        match self {
            Visibility::Public => '+',
            Visibility::Restricted(s) if s == "protected" => '#',
            Visibility::Crate | Visibility::Restricted(_) => '~',
            Visibility::Private => '-',
        }
    }
    pub fn is_public(&self) -> bool {
        *self == Visibility::Public
    }
}

/// What kind of type a declaration makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeKind {
    Struct,
    Enum,
    Trait,
    Union,
    /// A type alias.
    Alias,
}

impl TypeKind {
    /// The UML stereotype the diagrams show.
    pub fn stereotype(self) -> &'static str {
        match self {
            TypeKind::Struct => "struct",
            TypeKind::Enum => "enum",
            TypeKind::Trait => "trait",
            TypeKind::Union => "union",
            TypeKind::Alias => "type",
        }
    }
    pub fn keyword(self) -> &'static str {
        match self {
            TypeKind::Alias => "type",
            k => k.stereotype(),
        }
    }
}

/// A field of a struct, union or enum variant (tuple fields are named
/// `0`, `1`, ...).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub vis: Visibility,
    pub span: Span,
    pub doc: String,
}

/// An enum variant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<Field>,
    pub tuple: bool,
    pub discriminant: Option<String>,
    pub span: Span,
    pub doc: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: String,
}

/// A function: a method of a type or trait, or a free function.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Method {
    pub name: String,
    pub vis: Visibility,
    /// `&self`, `&mut self`, `self`, `self: Box<Self>`...; `None` for an
    /// associated (static) function.
    pub receiver: Option<String>,
    pub params: Vec<Param>,
    pub ret: Option<String>,
    /// `<T: Clone>` as written, or empty.
    pub generics: String,
    pub is_async: bool,
    pub is_unsafe: bool,
    pub is_const: bool,
    /// Declared without an implementation for subclasses to give (other
    /// languages than Rust: `abstract`, pure `virtual`).
    pub is_abstract: bool,
    /// Has a body (a trait method with a default, or any impl method).
    pub has_body: bool,
    /// The signature as written, from its modifiers or `fn` to before its
    /// body (no visibility).
    pub signature: String,
    pub span: Span,
    pub name_span: Span,
    pub doc: String,
}

impl Method {
    pub fn is_static(&self) -> bool {
        self.receiver.is_none()
    }
    /// The UML operation: `name(a: A, b: B): R`.
    pub fn uml(&self) -> String {
        let params: Vec<String> = self
            .params
            .iter()
            .map(|p| {
                if p.ty.is_empty() {
                    p.name.clone()
                } else {
                    format!("{}: {}", p.name, p.ty)
                }
            })
            .collect();
        match &self.ret {
            Some(r) => format!("{}({}): {r}", self.name, params.join(", ")),
            None => format!("{}({})", self.name, params.join(", ")),
        }
    }
}

/// A type declaration: struct, enum, trait, union or alias.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypeDecl {
    pub name: String,
    pub kind: Option<TypeKind>,
    pub vis: Visibility,
    /// The module it is declared in (`crate_name::a::b`).
    pub module: String,
    /// Its generic parameters as written (`T: Clone`, `'a`, `const N: usize`).
    pub generics: Vec<String>,
    pub derives: Vec<String>,
    /// Its other attributes (`non_exhaustive`, `repr(C)` ...).
    pub attrs: Vec<String>,
    pub fields: Vec<Field>,
    pub variants: Vec<Variant>,
    /// A trait's own methods (declared or with defaults).
    pub methods: Vec<Method>,
    /// A trait's supertraits.
    pub supertraits: Vec<String>,
    /// A trait's associated types.
    pub assoc_types: Vec<String>,
    /// Types it depends on besides its fields and signatures (a functor's
    /// parameter signatures and the functor an instantiation applies).
    pub uses: Vec<String>,
    /// A tuple struct; a unit struct.
    pub tuple: bool,
    pub unit: bool,
    /// What an alias names.
    pub alias_of: Option<String>,
    pub doc: String,
    /// What the diagrams call it when its language does not say "struct" or
    /// "trait" (`class`, `interface`, `record`, `typeclass`...); empty: the
    /// kind's own word.
    pub label: String,
    pub is_abstract: bool,
    /// Declared through a macro invocation: its spans are the
    /// invocation's, so it cannot be edited in place.
    pub from_macro: bool,
    /// The whole item (attributes and doc comments not included).
    pub span: Span,
    pub name_span: Span,
    /// The braces (or parentheses) holding its fields, variants or items.
    pub body_span: Option<Span>,
}

impl TypeDecl {
    pub fn kind(&self) -> TypeKind {
        self.kind.unwrap_or(TypeKind::Struct)
    }
    /// The word the diagrams show in guillemets: the language's own
    /// (`class`, `interface`) or the kind's.
    pub fn stereotype(&self) -> &str {
        if self.label.is_empty() {
            self.kind().stereotype()
        } else {
            &self.label
        }
    }
}

/// An `impl` block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImplDecl {
    /// The implementing type as written (`Foo<T>`), and its name (`Foo`).
    pub self_ty: String,
    pub self_name: String,
    /// The trait as written (`From<u32>`) and its path (`std::convert::From`).
    pub trait_ty: Option<String>,
    pub trait_path: Option<String>,
    pub module: String,
    pub generics: String,
    pub methods: Vec<Method>,
    pub assoc_types: Vec<(String, String)>,
    pub negative: bool,
    pub span: Span,
    pub body_span: Option<Span>,
}

/// One name a `use` brings in: its path's segments, and the name it gets.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct UsePath {
    pub segments: Vec<String>,
    pub alias: Option<String>,
    /// `path::*`.
    pub glob: bool,
}

impl UsePath {
    /// The name it is known by in the module.
    pub fn local_name(&self) -> Option<&str> {
        if self.glob {
            return None;
        }
        self.alias
            .as_deref()
            .or(self.segments.last().map(String::as_str))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UseDecl {
    pub module: String,
    pub paths: Vec<UsePath>,
    pub vis: Visibility,
    pub span: Span,
}

/// A `mod name;` or `mod name { ... }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModDecl {
    /// The module it declares (`crate_name::a::name`).
    pub path: String,
    pub name: String,
    pub vis: Visibility,
    pub inline: bool,
    pub span: Span,
}

/// What a language frontend read from one file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileModel {
    pub path: PathBuf,
    pub crate_name: String,
    /// The module the file is.
    pub module: String,
    pub types: Vec<TypeDecl>,
    pub impls: Vec<ImplDecl>,
    pub uses: Vec<UseDecl>,
    /// Free functions, with their module in `Method::doc`-free form (see
    /// `functions_module`).
    pub functions: Vec<(String, Method)>,
    pub mods: Vec<ModDecl>,
    /// Paths written out in the code (`crate::a::f()`, `super::B`), by
    /// the module they are in: module dependencies besides `use`.
    pub path_refs: Vec<(String, Vec<String>)>,
    /// The parser found syntax errors (the model still holds what it read).
    pub has_errors: bool,
}

/// A source file of a project, as a frontend sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub path: PathBuf,
    pub crate_name: String,
    /// The module the file is (`crate_name`, `crate_name::a::b`).
    pub module: String,
}

/// A language: which files are its, how they map to modules, how to read
/// one, and how to write code for the diagrams' edits.
pub trait Frontend: Send + Sync {
    fn language(&self) -> &'static str;
    /// The project's source files (from all its files), with their modules.
    fn source_files(&self, root: &Path, files: &[PathBuf]) -> Vec<SourceFile>;
    fn parse(&self, file: &SourceFile, text: &str) -> FileModel;
    fn codegen(&self) -> &dyn CodeGen;
}

/// A text edit: replace bytes `start..end` of the text with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl TextEdit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        TextEdit {
            start: at,
            end: at,
            text: text.into(),
        }
    }
    /// `source` with the edit made.
    pub fn apply(&self, source: &str) -> String {
        format!(
            "{}{}{}",
            &source[..self.start],
            self.text,
            &source[self.end..]
        )
    }
}

/// `source` with `edits` (not overlapping) made.
pub fn apply_edits(source: &str, edits: &[TextEdit]) -> String {
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.start));
    let mut out = source.to_string();
    for e in sorted {
        out = e.apply(&out);
    }
    out
}

/// The member a diagram edit acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberKind {
    Field,
    Method,
    Variant,
}

/// How a language writes the code the diagrams generate.  Each answers
/// edits of `source` (the file's current text, as the editor has it), or
/// why it cannot.
pub trait CodeGen {
    fn add_field(
        &self,
        source: &str,
        type_name: &str,
        name: &str,
        ty: &str,
        public: bool,
    ) -> Result<TextEdit, String>;
    fn add_method(
        &self,
        source: &str,
        type_name: &str,
        signature: &str,
        public: bool,
    ) -> Result<TextEdit, String>;
    fn add_variant(&self, source: &str, enum_name: &str, variant: &str)
    -> Result<TextEdit, String>;
    fn new_type(
        &self,
        source: &str,
        kind: TypeKind,
        name: &str,
        public: bool,
    ) -> Result<TextEdit, String>;
    /// `impl Trait for Type` with stubs of the trait's required methods.
    fn implement_trait(
        &self,
        source: &str,
        type_name: &str,
        trait_ref: &str,
        trait_decl: &TypeDecl,
    ) -> Result<TextEdit, String>;
    fn delete_member(
        &self,
        source: &str,
        type_name: &str,
        kind: MemberKind,
        name: &str,
    ) -> Result<TextEdit, String>;
    /// Whether `name` can name a type, field or function.
    fn is_identifier(&self, name: &str) -> bool;
}

// ---- the resolved model ---------------------------------------------------

/// How one type relates to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelKind {
    /// Owns it by value (or in a `Box`, a `Vec`...): a filled diamond.
    Composition,
    /// Shares it (`Rc`, `Arc`): a hollow diamond.
    Aggregation,
    /// Refers to it (`&T`, `Weak`, `dyn Trait`): an arrow.
    Association,
    /// Implements the trait: a dashed line, hollow triangle.
    Realization,
    /// A trait's supertrait: a solid line, hollow triangle.
    Generalization,
    /// Uses it in a method signature: a dashed arrow.
    Dependency,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Relation {
    pub from: String,
    pub to: String,
    pub kind: RelKind,
    /// The field that makes it (the role at the far end).
    pub role: Option<String>,
    /// How many: `1`, `0..1`, `*`, `N`.
    pub multiplicity: Option<String>,
}

/// An implementation of a trait by a type.
#[derive(Clone, Debug, PartialEq)]
pub struct TraitImpl {
    /// The trait's id when it is the project's, and as written.
    pub trait_id: Option<String>,
    pub trait_ty: String,
    pub file: PathBuf,
    pub span: Span,
    pub methods: Vec<Method>,
}

/// A type with all it has across the project.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeInfo {
    /// `crate_name::module::Name`.
    pub id: String,
    pub decl: TypeDecl,
    pub file: PathBuf,
    /// Methods of its inherent `impl` blocks, with their files.
    pub methods: Vec<(Method, PathBuf)>,
    pub impls: Vec<TraitImpl>,
}

impl TypeInfo {
    pub fn name(&self) -> &str {
        &self.decl.name
    }
    pub fn module(&self) -> &str {
        &self.decl.module
    }
    pub fn kind(&self) -> TypeKind {
        self.decl.kind()
    }
    /// The word the diagrams show for it (`class`, `trait`...).
    pub fn stereotype(&self) -> &str {
        self.decl.stereotype()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModuleInfo {
    pub path: String,
    pub crate_name: String,
    pub file: PathBuf,
    /// For an inline module, where it is.
    pub span: Option<Span>,
    pub types: usize,
    pub functions: usize,
}

impl ModuleInfo {
    /// The last segment (the crate name for a crate's root).
    pub fn name(&self) -> &str {
        self.path.rsplit("::").next().unwrap_or(&self.path)
    }
}

/// `from` uses `to` (`use` declarations and written-out paths).
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleDep {
    pub from: String,
    pub to: String,
    pub count: usize,
    /// Where the first `use` of it is.
    pub at: Option<(PathBuf, Span)>,
    /// Part of a dependency cycle.
    pub in_cycle: bool,
}

/// The resolved model of a project.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub types: Vec<TypeInfo>,
    by_id: HashMap<String, usize>,
    pub relations: Vec<Relation>,
    pub modules: Vec<ModuleInfo>,
    pub module_deps: Vec<ModuleDep>,
    /// Free functions: their module, file and declaration.
    pub functions: Vec<(String, PathBuf, Method)>,
}

impl Model {
    pub fn get(&self, id: &str) -> Option<&TypeInfo> {
        self.by_id.get(id).map(|&i| &self.types[i])
    }

    /// The types named `name` (several modules may have one); a C++ namespace's
    /// `ns::Name` answers to `Name` too.
    pub fn find_by_name(&self, name: &str) -> Vec<&TypeInfo> {
        self.types
            .iter()
            .filter(|t| {
                t.decl.name == name
                    || t.decl
                        .name
                        .rsplit_once("::")
                        .is_some_and(|(_, last)| last == name)
            })
            .collect()
    }

    pub fn types_in_module(&self, module: &str) -> Vec<&TypeInfo> {
        self.types
            .iter()
            .filter(|t| t.decl.module == module)
            .collect()
    }

    pub fn module(&self, path: &str) -> Option<&ModuleInfo> {
        self.modules.iter().find(|m| m.path == path)
    }

    /// The types implementing trait `trait_id`.
    pub fn implementors(&self, trait_id: &str) -> Vec<&TypeInfo> {
        let direct = |t: &TypeInfo| {
            t.impls
                .iter()
                .any(|i| i.trait_id.as_deref() == Some(trait_id))
        };
        // A class derived from an implementor implements it too (classes only: a
        // trait that extends another is no implementation).
        let mut ids: BTreeSet<&str> = self
            .types
            .iter()
            .filter(|t| direct(t))
            .map(|t| t.id.as_str())
            .collect();
        loop {
            let more: Vec<&str> = self
                .relations
                .iter()
                .filter(|r| r.kind == RelKind::Generalization && ids.contains(r.to.as_str()))
                .filter(|r| {
                    self.get(&r.from)
                        .is_some_and(|t| t.kind() != TypeKind::Trait)
                })
                .map(|r| r.from.as_str())
                .filter(|f| !ids.contains(f))
                .collect();
            if more.is_empty() {
                break;
            }
            ids.extend(more);
        }
        self.types
            .iter()
            .filter(|t| ids.contains(t.id.as_str()))
            .collect()
    }

    /// The type declared (or with an impl block) at `pos` of `file`: the
    /// innermost one whose item contains it.
    pub fn type_at(&self, file: &Path, pos: Pos) -> Option<&TypeInfo> {
        let inside = |s: &Span| s.start <= pos && pos <= s.end;
        let same = |p: &Path| same_file(p, file);
        self.types
            .iter()
            .filter(|t| same(&t.file) && inside(&t.decl.span))
            .min_by_key(|t| t.decl.span.end_byte - t.decl.span.start_byte)
            .or_else(|| {
                self.types.iter().find(|t| {
                    t.impls.iter().any(|i| same(&i.file) && inside(&i.span))
                        || t.methods.iter().any(|(m, f)| same(f) && inside(&m.span))
                })
            })
    }

    /// The type with name `word` that code in `file` most likely means.
    pub fn type_named_from(&self, word: &str, file: &Path) -> Option<&TypeInfo> {
        let all = self.find_by_name(word);
        if all.len() <= 1 {
            return all.into_iter().next();
        }
        let module = self
            .modules
            .iter()
            .filter(|m| same_file(&m.file, file))
            .map(|m| m.path.clone())
            .next()
            .unwrap_or_default();
        all.iter()
            .find(|t| t.decl.module == module)
            .or_else(|| all.iter().find(|t| same_file(&t.file, file)))
            .or(all.first())
            .copied()
    }

    /// Links the files' declarations into types, relations and module
    /// dependencies.
    pub fn resolve(files: &[&FileModel]) -> Model {
        let mut m = Model::default();
        // Modules: each file's, the inline ones and the declared ones.
        let mut modules: BTreeMap<String, ModuleInfo> = BTreeMap::new();
        for f in files {
            modules
                .entry(f.module.clone())
                .or_insert_with(|| ModuleInfo {
                    path: f.module.clone(),
                    crate_name: f.crate_name.clone(),
                    file: f.path.clone(),
                    span: None,
                    types: 0,
                    functions: 0,
                });
            for d in f.mods.iter().filter(|d| d.inline) {
                modules.entry(d.path.clone()).or_insert_with(|| ModuleInfo {
                    path: d.path.clone(),
                    crate_name: f.crate_name.clone(),
                    file: f.path.clone(),
                    span: Some(d.span),
                    types: 0,
                    functions: 0,
                });
            }
        }
        let crate_names: BTreeSet<String> = files.iter().map(|f| f.crate_name.clone()).collect();
        // Types.
        for f in files {
            for t in &f.types {
                let id = format!("{}::{}", t.module, t.name);
                if m.by_id.contains_key(&id) {
                    continue;
                }
                m.by_id.insert(id.clone(), m.types.len());
                m.types.push(TypeInfo {
                    id,
                    decl: t.clone(),
                    file: f.path.clone(),
                    methods: Vec::new(),
                    impls: Vec::new(),
                });
                if let Some(mi) = modules.get_mut(&t.module) {
                    mi.types += 1;
                }
            }
            for (module, func) in &f.functions {
                m.functions
                    .push((module.clone(), f.path.clone(), func.clone()));
                if let Some(mi) = modules.get_mut(module) {
                    mi.functions += 1;
                }
            }
        }
        m.modules = modules.into_values().collect();
        let module_set: BTreeSet<String> = m.modules.iter().map(|x| x.path.clone()).collect();
        let resolver = Resolver::new(&m, files, &crate_names, &module_set);
        // Implementations.
        let mut impls_of: Vec<(usize, Option<TraitImpl>, Vec<Method>, PathBuf)> = Vec::new();
        for f in files {
            for imp in &f.impls {
                resolver.enter(&imp.self_ty);
                let Some(target) = resolver.type_id(&imp.self_name, &imp.module, &f.path) else {
                    continue;
                };
                let Some(&ti) = m.by_id.get(&target) else {
                    continue;
                };
                match (&imp.trait_ty, &imp.trait_path) {
                    (Some(tt), Some(tp)) if !imp.negative => {
                        let trait_id = resolver
                            .type_path_id(tp, &imp.module, &f.path)
                            .filter(|id| m.get(id).is_some_and(|t| t.kind() == TypeKind::Trait));
                        impls_of.push((
                            ti,
                            Some(TraitImpl {
                                trait_id,
                                trait_ty: tt.clone(),
                                file: f.path.clone(),
                                span: imp.span,
                                methods: imp.methods.clone(),
                            }),
                            Vec::new(),
                            f.path.clone(),
                        ));
                    }
                    (None, _) => impls_of.push((ti, None, imp.methods.clone(), f.path.clone())),
                    _ => {}
                }
            }
        }
        for (ti, trait_impl, methods, file) in impls_of {
            let t = &mut m.types[ti];
            match trait_impl {
                Some(i) => t.impls.push(i),
                None => {
                    for x in methods {
                        // A declaration and its definition (C++ header and source) are one method.
                        let key = |y: &Method| {
                            (
                                y.name.clone(),
                                y.params.iter().map(|p| p.ty.clone()).collect::<Vec<_>>(),
                            )
                        };
                        match t.methods.iter().position(|(y, _)| key(y) == key(&x)) {
                            Some(at) => {
                                if t.methods[at].0.has_body && !x.has_body {
                                    t.methods[at] = (x, file.clone());
                                }
                            }
                            None => t.methods.push((x, file.clone())),
                        }
                    }
                }
            }
        }
        // Structural conformance (Go interfaces, Python protocols): a type with
        // an interface's methods realizes it without saying so.
        {
            let resolver = Resolver::new(&m, files, &crate_names, &module_set);
            let mut found = explicit_impls(&m, &resolver);
            found.extend(structural_impls(&m, &resolver));
            for (ti, imp) in found {
                if !m.types[ti].impls.iter().any(|x| x.trait_id == imp.trait_id) {
                    m.types[ti].impls.push(imp);
                }
            }
        }
        // Relations.
        let resolver = Resolver::new(&m, files, &crate_names, &module_set);
        let mut rels: Vec<Relation> = Vec::new();
        let mut seen: BTreeSet<(String, String, RelKind, Option<String>)> = BTreeSet::new();
        let mut push = |r: Relation, rels: &mut Vec<Relation>| {
            if r.from != r.to || r.kind != RelKind::Dependency {
                let key = (r.from.clone(), r.to.clone(), r.kind, r.role.clone());
                if seen.insert(key) {
                    rels.push(r);
                }
            }
        };
        for t in &m.types {
            resolver.enter(&t.decl.name);
            let d = &t.decl;
            let fields =
                d.fields
                    .iter()
                    .map(|f| (f.name.clone(), &f.ty))
                    .chain(d.variants.iter().flat_map(|v| {
                        v.fields.iter().map(move |f| {
                            (
                                if v.fields.len() == 1 && v.tuple {
                                    v.name.clone()
                                } else {
                                    format!("{}.{}", v.name, f.name)
                                },
                                &f.ty,
                            )
                        })
                    }));
            let own = generic_names(&d.generics);
            for (role, ty) in fields {
                let ty =
                    typeref::expand_aliases(ty, &|p| resolver.alias_def(p, &d.module, &t.file));
                for u in typeref::analyze(&ty) {
                    // A type parameter is not the project's type of that name.
                    if own.contains(&u.path) {
                        continue;
                    }
                    let Some(to) = resolver.type_path_id(&u.path, &d.module, &t.file) else {
                        continue;
                    };
                    let kind = match u.kind {
                        typeref::Ownership::Owned => RelKind::Composition,
                        typeref::Ownership::Shared => RelKind::Aggregation,
                        typeref::Ownership::Borrowed => RelKind::Association,
                    };
                    push(
                        Relation {
                            from: t.id.clone(),
                            to,
                            kind,
                            role: Some(role.clone()),
                            multiplicity: Some(u.multiplicity.clone()),
                        },
                        &mut rels,
                    );
                }
            }
            // An alias depends on what it names.
            if d.kind() == TypeKind::Alias
                && let Some(a) = &d.alias_of
            {
                let a = typeref::expand_aliases(a, &|p| resolver.alias_def(p, &d.module, &t.file));
                for u in typeref::analyze(&a) {
                    if let Some(to) = resolver
                        .type_path_id(&u.path, &d.module, &t.file)
                        .filter(|to| *to != t.id)
                    {
                        push(
                            Relation {
                                from: t.id.clone(),
                                to,
                                kind: RelKind::Dependency,
                                role: None,
                                multiplicity: None,
                            },
                            &mut rels,
                        );
                    }
                }
            }
            // C++ `private` / `protected` inheritance (kept as an attribute).
            let access_role = |base: &str| -> Option<String> {
                ["private", "protected"]
                    .into_iter()
                    .find(|w| {
                        d.attrs.iter().any(|a| {
                            a.strip_prefix(w).and_then(|r| r.strip_prefix("-base:")) == Some(base)
                        })
                    })
                    .map(str::to_string)
            };
            for i in &t.impls {
                if let Some(tid) = &i.trait_id {
                    push(
                        Relation {
                            from: t.id.clone(),
                            to: tid.clone(),
                            kind: RelKind::Realization,
                            role: access_role(&symbols::simple_name(&i.trait_ty)),
                            multiplicity: None,
                        },
                        &mut rels,
                    );
                }
            }
            for s in &d.supertraits {
                if let Some(to) = resolver.type_path_id(&typeref::base_path(s), &d.module, &t.file)
                {
                    // A class that extends an interface (a Python protocol, a C++
                    // pure-virtual class, an interface embedded in a Go struct) realizes it.
                    let realizes = t.kind() != TypeKind::Trait
                        && m.get(&to).is_some_and(|x| x.kind() == TypeKind::Trait);
                    push(
                        Relation {
                            from: t.id.clone(),
                            to,
                            kind: if realizes {
                                RelKind::Realization
                            } else {
                                RelKind::Generalization
                            },
                            role: access_role(s),
                            multiplicity: None,
                        },
                        &mut rels,
                    );
                }
            }
            for u in &d.uses {
                if let Some(to) = resolver
                    .type_path_id(&typeref::base_path(u), &d.module, &t.file)
                    .filter(|to| *to != t.id)
                {
                    push(
                        Relation {
                            from: t.id.clone(),
                            to,
                            kind: RelKind::Association,
                            role: None,
                            multiplicity: None,
                        },
                        &mut rels,
                    );
                }
            }
            // Signatures: dependencies.
            let sigs = t.methods.iter().map(|(x, _)| x).chain(d.methods.iter());
            for meth in sigs {
                let mut shadow = own.clone();
                shadow.extend(generic_names(&typeref::split_generics(&meth.generics)));
                for ty in meth.params.iter().map(|p| &p.ty).chain(meth.ret.iter()) {
                    let ty =
                        typeref::expand_aliases(ty, &|p| resolver.alias_def(p, &d.module, &t.file));
                    for u in typeref::analyze(&ty) {
                        if shadow.contains(&u.path) {
                            continue;
                        }
                        if let Some(to) = resolver
                            .type_path_id(&u.path, &d.module, &t.file)
                            .filter(|to| *to != t.id)
                        {
                            push(
                                Relation {
                                    from: t.id.clone(),
                                    to,
                                    kind: RelKind::Dependency,
                                    role: None,
                                    multiplicity: None,
                                },
                                &mut rels,
                            );
                        }
                    }
                }
            }
        }
        // A dependency is noise where a stronger relation exists.
        let strong: BTreeSet<(String, String)> = rels
            .iter()
            .filter(|r| r.kind != RelKind::Dependency)
            .map(|r| (r.from.clone(), r.to.clone()))
            .collect();
        rels.retain(|r| {
            r.kind != RelKind::Dependency || !strong.contains(&(r.from.clone(), r.to.clone()))
        });
        // Module dependencies: (from, to) -> how many uses, and where the first one is.
        type UseCount = (usize, Option<(PathBuf, Span)>);
        let mut deps: BTreeMap<(String, String), UseCount> = BTreeMap::new();
        for f in files {
            for u in &f.uses {
                for p in &u.paths {
                    if let Some(to) = resolver.module_of_path(&p.segments, &u.module, p.glob)
                        && to != u.module
                        && !u.module.starts_with(&format!("{to}::"))
                    {
                        let e = deps.entry((u.module.clone(), to)).or_insert((0, None));
                        e.0 += 1;
                        e.1.get_or_insert((f.path.clone(), u.span));
                    }
                }
            }
            for (module, segs) in &f.path_refs {
                if let Some(to) = resolver.module_of_path(segs, module, false)
                    && to != *module
                    && !module.starts_with(&format!("{to}::"))
                {
                    deps.entry((module.clone(), to)).or_insert((0, None)).0 += 1;
                }
            }
        }
        m.module_deps = deps
            .into_iter()
            .map(|((from, to), (count, at))| ModuleDep {
                from,
                to,
                count,
                at,
                in_cycle: false,
            })
            .collect();
        let cyclic = cycle_edges(
            &m.module_deps
                .iter()
                .map(|d| (d.from.as_str(), d.to.as_str()))
                .collect::<Vec<_>>(),
        );
        for (i, d) in m.module_deps.iter_mut().enumerate() {
            d.in_cycle = cyclic[i];
        }
        rels.sort_by(|a, b| {
            (&a.from, &a.to, a.kind, &a.role).cmp(&(&b.from, &b.to, b.kind, &b.role))
        });
        m.relations = rels;
        m
    }
}

type MethodSet = (BTreeSet<(String, usize)>, bool);

/// The methods of the standard library interfaces Go types embed or satisfy.
fn std_interface(name: &str) -> Option<&'static [(&'static str, usize)]> {
    Some(match name {
        "Closer" => &[("Close", 0)],
        "Reader" => &[("Read", 1)],
        "Writer" => &[("Write", 1)],
        "Stringer" => &[("String", 0)],
        "ReadCloser" => &[("Read", 1), ("Close", 0)],
        "WriteCloser" => &[("Write", 1), ("Close", 0)],
        "ReadWriter" => &[("Read", 1), ("Write", 1)],
        "ReadWriteCloser" => &[("Read", 1), ("Write", 1), ("Close", 0)],
        "Handler" => &[("ServeHTTP", 2)],
        "Locker" => &[("Lock", 0), ("Unlock", 0)],
        _ => return None,
    })
}

/// The methods (name, parameter count) `idx` has: its own, and those of its
/// bases and embedded types; false when one of those bases is not the
/// project's (so the set may be incomplete).
fn method_set(
    m: &Model,
    resolver: &Resolver,
    idx: usize,
    depth: usize,
    memo: &mut HashMap<usize, MethodSet>,
) -> MethodSet {
    if let Some(r) = memo.get(&idx) {
        return r.clone();
    }
    if depth > 8 {
        return (BTreeSet::new(), false);
    }
    let t = &m.types[idx];
    resolver.enter(&t.decl.name);
    let mut out: BTreeSet<(String, usize)> = t
        .methods
        .iter()
        .map(|(x, _)| x)
        .chain(t.decl.methods.iter())
        .map(|x| (x.name.clone(), x.params.len()))
        .collect();
    let mut complete = true;
    for s in &t.decl.supertraits {
        if let Some(known) = s.strip_prefix("std::").and_then(std_interface) {
            out.extend(known.iter().map(|(n, c)| (n.to_string(), *c)));
            continue;
        }
        let base = resolver
            .type_path_id(&typeref::base_path(s), &t.decl.module, &t.file)
            .and_then(|id| m.by_id.get(&id).copied())
            .filter(|b| *b != idx);
        match base {
            Some(b) => {
                let (more, c) = method_set(m, resolver, b, depth + 1, memo);
                out.extend(more);
                complete &= c;
            }
            None => complete = false,
        }
    }
    memo.insert(idx, (out.clone(), complete));
    (out, complete)
}

/// A class whose base is an interface (a C++ pure-virtual class, a Python
/// protocol or abstract class used as one) implements it: the realizations
/// that bases give, as the implementations the interface lists.
fn explicit_impls(m: &Model, resolver: &Resolver) -> Vec<(usize, TraitImpl)> {
    let mut out = Vec::new();
    for (ti, t) in m.types.iter().enumerate() {
        if t.kind() == TypeKind::Trait {
            continue;
        }
        resolver.enter(&t.decl.name);
        for s in &t.decl.supertraits {
            let Some(id) = resolver.type_path_id(&typeref::base_path(s), &t.decl.module, &t.file)
            else {
                continue;
            };
            if let Some(i) = m.get(&id).filter(|i| i.kind() == TypeKind::Trait) {
                out.push((
                    ti,
                    TraitImpl {
                        trait_id: Some(id.clone()),
                        trait_ty: i.decl.name.clone(),
                        file: t.file.clone(),
                        span: t.decl.name_span,
                        methods: Vec::new(),
                    },
                ));
            }
        }
    }
    out
}

/// The realizations structural interfaces (marked `structural`, or
/// `structural-names` to compare names only) have by method sets.
fn structural_impls(m: &Model, resolver: &Resolver) -> Vec<(usize, TraitImpl)> {
    let mut out = Vec::new();
    let mut memo = HashMap::new();
    for (ii, i) in m.types.iter().enumerate() {
        let names_only = i.decl.attrs.iter().any(|a| a == "structural-names");
        if i.kind() != TypeKind::Trait
            || !(names_only || i.decl.attrs.iter().any(|a| a == "structural"))
        {
            continue;
        }
        let (need, complete) = method_set(m, resolver, ii, 0, &mut memo);
        if need.is_empty() || !complete {
            continue;
        }
        for (ti, t) in m.types.iter().enumerate() {
            if ti == ii
                || t.kind() == TypeKind::Trait
                || t.impls
                    .iter()
                    .any(|x| x.trait_id.as_deref() == Some(i.id.as_str()))
            {
                continue;
            }
            let (have, _) = method_set(m, resolver, ti, 0, &mut memo);
            let ok = need.iter().all(|(n, c)| {
                have.iter()
                    .any(|(hn, hc)| hn == n && (names_only || hc == c))
            });
            if ok {
                out.push((
                    ti,
                    TraitImpl {
                        trait_id: Some(i.id.clone()),
                        trait_ty: i.decl.name.clone(),
                        file: t.file.clone(),
                        span: t.decl.name_span,
                        methods: Vec::new(),
                    },
                ));
            }
        }
    }
    out
}

/// The names of the type parameters among generic parameters as declared
/// (`T: Clone` is `T`; lifetimes and `const` parameters are not types).
fn generic_names(generics: &[String]) -> HashSet<String> {
    generics
        .iter()
        .filter(|g| !g.trim_start().starts_with('\'') && !g.trim_start().starts_with("const "))
        .map(|g| {
            g.trim()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|n| !n.is_empty())
        .collect()
}

/// Which of `edges` lie on a cycle (both ends in one strongly connected
/// component of more than one node, or a self loop).
pub fn cycle_edges(edges: &[(&str, &str)]) -> Vec<bool> {
    let mut names: Vec<&str> = edges.iter().flat_map(|(a, b)| [*a, *b]).collect();
    names.sort();
    names.dedup();
    let idx = |n: &str| names.binary_search(&n).unwrap();
    let n = names.len();
    let mut adj = vec![Vec::new(); n];
    for (a, b) in edges {
        adj[idx(a)].push(idx(b));
    }
    // Tarjan, iteratively.
    let (mut index, mut low, mut on, mut comp) = (
        vec![usize::MAX; n],
        vec![0; n],
        vec![false; n],
        vec![usize::MAX; n],
    );
    let (mut stack, mut counter, mut ncomp) = (Vec::new(), 0, 0);
    for s in 0..n {
        if index[s] != usize::MAX {
            continue;
        }
        let mut work: Vec<(usize, usize)> = vec![(s, 0)];
        while let Some(&mut (v, ref mut i)) = work.last_mut() {
            if *i == 0 && index[v] == usize::MAX {
                index[v] = counter;
                low[v] = counter;
                counter += 1;
                stack.push(v);
                on[v] = true;
            }
            if *i < adj[v].len() {
                let w = adj[v][*i];
                *i += 1;
                if index[w] == usize::MAX {
                    work.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(p, _)) = work.last() {
                low[p] = low[p].min(low[v]);
            }
            if low[v] == index[v] {
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    comp[w] = ncomp;
                    if w == v {
                        break;
                    }
                }
                ncomp += 1;
            }
        }
    }
    let mut size = vec![0; ncomp];
    for c in &comp {
        size[*c] += 1;
    }
    edges
        .iter()
        .map(|(a, b)| {
            let (x, y) = (idx(a), idx(b));
            x == y || (comp[x] == comp[y] && size[comp[x]] > 1)
        })
        .collect()
}

/// The key [`same_file`] compares by (Windows: backslashes, lower case).
fn file_key(p: &Path) -> String {
    if cfg!(windows) {
        p.to_string_lossy().replace('/', "\\").to_lowercase()
    } else {
        p.to_string_lossy().into_owned()
    }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    crate::lsp::same_path(a, b)
}

/// Finds what names mean, from a module.
struct Resolver<'a> {
    model: &'a Model,
    /// The `use` paths of each module.
    uses: HashMap<&'a str, Vec<&'a UsePath>>,
    /// The types by name.
    names: HashMap<&'a str, Vec<usize>>,
    /// The types titled `ns::Name` (a C++ namespace's), by `Name`.
    short: HashMap<&'a str, Vec<usize>>,
    crate_names: &'a BTreeSet<String>,
    modules: &'a BTreeSet<String>,
    /// The names of the type aliases.
    alias_names: HashSet<&'a str>,
    /// Answers of `type_path_id`, by (module, path).
    memo: std::cell::RefCell<HashMap<(String, String, String), Option<String>>>,
    /// The C++ namespace of the type whose names are being resolved.
    scope: std::cell::RefCell<String>,
}

impl<'a> Resolver<'a> {
    fn new(
        model: &'a Model,
        files: &'a [&'a FileModel],
        crate_names: &'a BTreeSet<String>,
        modules: &'a BTreeSet<String>,
    ) -> Self {
        let mut uses: HashMap<&'a str, Vec<&'a UsePath>> = HashMap::new();
        for f in files {
            for u in &f.uses {
                uses.entry(u.module.as_str())
                    .or_default()
                    .extend(u.paths.iter());
            }
        }
        let mut names: HashMap<&'a str, Vec<usize>> = HashMap::new();
        for (i, t) in model.types.iter().enumerate() {
            names.entry(t.decl.name.as_str()).or_default().push(i);
        }
        let mut short: HashMap<&'a str, Vec<usize>> = HashMap::new();
        for (i, t) in model.types.iter().enumerate() {
            if let Some((_, last)) = t.decl.name.rsplit_once("::") {
                short.entry(last).or_default().push(i);
            }
        }
        let alias_names = model
            .types
            .iter()
            .filter(|t| {
                t.decl.kind() == TypeKind::Alias
                    && t.decl.alias_of.is_some()
                    && !t.decl.attrs.iter().any(|a| a == "defined")
            })
            .map(|t| t.decl.name.as_str())
            .collect();
        Resolver {
            model,
            uses,
            names,
            short,
            crate_names,
            modules,
            alias_names,
            memo: Default::default(),
            scope: Default::default(),
        }
    }

    /// Names are resolved for the type called `name`: a namespace's type sees
    /// its own namespace (and those around it) before the others.
    fn enter(&self, name: &str) {
        let ns = name.rsplit_once("::").map_or("", |(ns, _)| ns);
        if *self.scope.borrow() != ns {
            *self.scope.borrow_mut() = ns.to_string();
        }
    }

    /// Of the types sharing a short name, those of the innermost namespace of
    /// the scope that has one (`a::b` before `a` before the global ones).
    fn nearest_ns<'t>(&self, cands: Vec<&'t TypeInfo>) -> Vec<&'t TypeInfo> {
        if cands.len() < 2 {
            return cands;
        }
        let scope = self.scope.borrow().clone();
        let mut ns = scope.as_str();
        loop {
            let hit: Vec<&TypeInfo> = cands
                .iter()
                .copied()
                .filter(|t| t.decl.name.rsplit_once("::").map_or("", |(n, _)| n) == ns)
                .collect();
            if !hit.is_empty() {
                return hit;
            }
            match ns.rsplit_once("::") {
                Some((outer, _)) => ns = outer,
                None if !ns.is_empty() => ns = "",
                None => return cands,
            }
        }
    }

    fn crate_of(module: &str) -> &str {
        module.split("::").next().unwrap_or(module)
    }

    fn parent(module: &str) -> String {
        match module.rsplit_once("::") {
            Some((p, _)) => p.to_string(),
            None => module.to_string(),
        }
    }

    /// The `use` declarations of `module`.
    fn uses_of<'b>(&'b self, module: &'b str) -> impl Iterator<Item = &'b UsePath> + 'b {
        self.uses
            .get(module)
            .into_iter()
            .flat_map(|v| v.iter().copied())
    }

    /// The absolute path (`crate_name::...`) `segs` means in `module`, if
    /// it is the project's (the first segment resolved).
    fn absolute(&self, segs: &[String], module: &str) -> Option<Vec<String>> {
        let first = segs.first()?;
        let mut out: Vec<String> = match first.as_str() {
            "crate" | "$crate" => vec![Self::crate_of(module).to_string()],
            "self" => module.split("::").map(str::to_string).collect(),
            "super" => {
                let mut base: Vec<String> = module.split("::").map(str::to_string).collect();
                let mut k = 0;
                while segs.get(k).is_some_and(|s| s == "super") {
                    base.pop();
                    k += 1;
                }
                if base.is_empty() {
                    return None;
                }
                base.extend(segs[k..].iter().cloned());
                return Some(base);
            }
            name => {
                let child = format!("{module}::{name}");
                if self.modules.contains(&child) {
                    module.split("::").map(str::to_string).collect()
                } else if self.crate_names.contains(name) {
                    Vec::new()
                } else {
                    // A name a `use` brought in (`use super::x; x::Y`).
                    // Several imports may be known by one name (Go's candidates for a
                    // package path): the one that leads to a module.
                    let cands: Vec<&UsePath> = self
                        .uses_of(module)
                        .filter(|u| u.local_name() == Some(name))
                        .collect();
                    let used: &UsePath = cands
                        .iter()
                        .find(|u| {
                            cands.len() > 1
                                && self
                                    .absolute(&u.segments, module)
                                    .is_some_and(|a| self.modules.contains(&a.join("::")))
                        })
                        .or(cands.first())
                        .copied()?;
                    if used.segments.first().is_some_and(|f| f == name) && used.alias.is_none() {
                        return None;
                    }
                    let mut p = self.absolute(&used.segments, module)?;
                    p.extend(segs[1..].iter().cloned());
                    return Some(p);
                }
            }
        };
        if !matches!(first.as_str(), "crate" | "$crate" | "self") {
            out.push(first.clone());
        }
        out.extend(segs[1..].iter().cloned());
        Some(out)
    }

    /// The id of the type at the absolute path `abs`: declared there, or
    /// re-exported there by a `pub use` (`pub use inner::Thing`,
    /// `pub use a::B as C`, a glob), followed through a few levels.
    fn exported_id(&self, abs: Vec<String>, depth: usize) -> Option<String> {
        let id = abs.join("::");
        if self.model.by_id.contains_key(&id) {
            return Some(id);
        }
        if depth >= 6 || abs.len() < 2 {
            return None;
        }
        let (name, module) = (abs.last()?, abs[..abs.len() - 1].join("::"));
        // A module renamed by a `pub use inner as outer;`.
        if abs.len() >= 3 && !self.modules.contains(&module) {
            let parent = abs[..abs.len() - 2].join("::");
            let seg = &abs[abs.len() - 2];
            for u in self.uses_of(&parent) {
                if u.local_name() == Some(seg.as_str())
                    && let Some(mut target) = self.absolute(&u.segments, &parent)
                    && self.modules.contains(&target.join("::"))
                {
                    target.push(name.clone());
                    if let Some(id) = self.exported_id(target, depth + 1) {
                        return Some(id);
                    }
                }
            }
        }
        for u in self.uses_of(&module) {
            let target = if u.local_name() == Some(name.as_str()) {
                self.absolute(&u.segments, &module)
            } else if u.glob {
                self.absolute(&u.segments, &module).map(|mut a| {
                    a.push(name.clone());
                    a
                })
            } else {
                None
            };
            if let Some(t) = target
                && t != abs
                && let Some(id) = self.exported_id(t, depth + 1)
            {
                return Some(id);
            }
        }
        None
    }

    /// What the type alias `path` names, when it is the project's.
    fn alias_def(&self, path: &str, module: &str, file: &Path) -> Option<typeref::AliasDef> {
        let last = path.rsplit("::").next()?;
        if !self.alias_names.contains(last) {
            return None;
        }
        let id = self.type_path_id(path, module, file)?;
        let d = &self.model.get(&id)?.decl;
        (d.kind() == TypeKind::Alias)
            .then(|| d.alias_of.clone().map(|a| (d.generics.clone(), a)))
            .flatten()
    }

    /// The id of the type `name` (one segment) means in `module` of `file`.
    fn type_id(&self, name: &str, module: &str, file: &Path) -> Option<String> {
        self.type_path_id(name, module, file)
    }

    /// The id of the type a path (`Foo`, `a::Foo`, `crate::a::Foo`) means.
    /// Remembered per module: the same few names (`String`, `u32`...) are
    /// asked for by every field, and each answer scans the module's `use`s.
    fn type_path_id(&self, path: &str, module: &str, file: &Path) -> Option<String> {
        let key = (
            module.to_string(),
            path.to_string(),
            self.scope.borrow().clone(),
        );
        if let Some(hit) = self.memo.borrow().get(&key) {
            return hit.clone();
        }
        let found = self.type_path_id_uncached(path, module, file);
        self.memo.borrow_mut().insert(key, found.clone());
        found
    }

    fn type_path_id_uncached(&self, path: &str, module: &str, file: &Path) -> Option<String> {
        let segs: Vec<String> = path
            .split("::")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let name = segs.last()?.clone();
        if name == "Self" {
            return None;
        }
        if segs.len() > 1 {
            // A nested class is named `Outer::Inner` where it is declared.
            let here = format!("{module}::{}", segs.join("::"));
            if self.model.by_id.contains_key(&here) {
                return Some(here);
            }
            // A type of a nested module in a language that flattens modules into
            // one (OCaml: `Heap.Make.t` is declared as the type `Heap.Make.t`).
            if let Some(id) = self.dotted_id(&segs, module) {
                return Some(id);
            }
            let found = self
                .absolute(&segs, module)
                .and_then(|abs| self.exported_id(abs, 0));
            if found.is_some() {
                return found;
            }
            // `ns::Name`, the title of a namespace's type.
            let joined = segs.join("::");
            let krate = Self::crate_of(module);
            let mut hits = self
                .names
                .get(joined.as_str())
                .into_iter()
                .flatten()
                .map(|&i| &self.model.types[i])
                .filter(|t| Self::crate_of(&t.decl.module) == krate);
            return hits.next().map(|t| t.id.clone());
        }
        // In this module; then brought in by `use`; then any module's
        // only one; then the one in this crate.
        let here = format!("{module}::{name}");
        if self.model.by_id.contains_key(&here) {
            return Some(here);
        }
        // A type of a C++ namespace of this module (`ns::Name`, written `Name`).
        let local: Vec<&TypeInfo> = self
            .short
            .get(name.as_str())
            .into_iter()
            .flatten()
            .map(|&i| &self.model.types[i])
            .filter(|t| t.decl.module == module)
            .collect();
        if let Some(t) = self.nearest_ns(local).first() {
            return Some(t.id.clone());
        }
        // Inline modules see their parent's uses only through `super`, but
        // a file's own module is what most code uses.
        // An explicit import beats a glob, whatever their order.
        if let Some(u) = self
            .uses_of(module)
            .find(|u| u.local_name() == Some(name.as_str()))
        {
            let abs = self.absolute(&u.segments, module)?;
            return self.exported_id(abs, 0);
        }
        for u in self.uses_of(module) {
            if u.glob
                && let Some(mut abs) = self.absolute(&u.segments, module)
            {
                abs.push(name.clone());
                if let Some(id) = self.exported_id(abs, 0) {
                    return Some(id);
                }
            }
        }
        let all: Vec<&TypeInfo> = self
            .names
            .get(name.as_str())
            .into_iter()
            .chain(self.short.get(name.as_str()))
            .flatten()
            .map(|&i| &self.model.types[i])
            .collect();
        let all = self.nearest_ns(all);
        let _ = file;
        match all.len() {
            0 => None,
            1 => Some(all[0].id.clone()),
            _ => {
                let krate = Self::crate_of(module);
                let mine: Vec<&&TypeInfo> = all
                    .iter()
                    .filter(|t| Self::crate_of(&t.decl.module) == krate)
                    .collect();
                // The nearest module: the parent's, then a sibling's.
                let parent = Self::parent(module);
                mine.iter()
                    .find(|t| t.decl.module == parent)
                    .or(if mine.len() == 1 { mine.first() } else { None })
                    .map(|t| t.id.clone())
            }
        }
    }

    /// The type whose own name is the dotted path `segs`, or ends with it
    /// (`Heap.Make.t` for `Make.t`), the nearest module's first.
    fn dotted_id(&self, segs: &[String], module: &str) -> Option<String> {
        let dotted = segs.join(".");
        let suffix = format!(".{dotted}");
        let hits: Vec<&TypeInfo> = self
            .names
            .iter()
            .filter(|(n, _)| **n == dotted || n.ends_with(&suffix))
            .flat_map(|(_, v)| v.iter().map(|&i| &self.model.types[i]))
            .collect();
        let mut hits = hits;
        hits.sort_by(|a, b| a.id.cmp(&b.id));
        hits.iter()
            .find(|t| t.decl.module == module)
            .or(hits.first())
            .map(|t| t.id.clone())
    }

    /// The project module a `use` path (or a written-out path) leads to:
    /// the longest prefix that is a module.
    fn module_of_path(&self, segs: &[String], module: &str, glob: bool) -> Option<String> {
        let abs = self.absolute(segs, module)?;
        let mut n = abs.len();
        if !glob && n > 1 {
            // `a::b::Item`: at most `a::b` unless `Item` is itself a module.
            let full = abs.join("::");
            if self.modules.contains(&full) {
                return Some(full);
            }
            n -= 1;
        }
        while n > 0 {
            let p = abs[..n].join("::");
            if self.modules.contains(&p) {
                return Some(p);
            }
            n -= 1;
        }
        None
    }
}

// ---- the project's model, per file ------------------------------------------

/// A file the model read: what it is, when, and what it found.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub file: SourceFile,
    pub model: FileModel,
    /// The file's time when read from disk; `None` when read from an
    /// editor (its text may be newer than the file).
    pub stamp: Option<SystemTime>,
    pub hash: u64,
}

/// A project's model: every source file's declarations, and the resolved
/// [`Model`] (rebuilt when a file changes).
pub struct ProjectModel {
    pub root: PathBuf,
    frontend: Box<dyn Frontend>,
    pub files: BTreeMap<PathBuf, FileEntry>,
    /// `files`' keys by [`file_key`] (kept with `files`).
    index: HashMap<String, PathBuf>,
    pub model: Model,
    /// Source files that could not be read at all.
    pub unreadable: Vec<PathBuf>,
    /// Bumped on every change, so views know to rebuild.
    pub generation: u64,
}

impl std::fmt::Debug for ProjectModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ProjectModel({}, {} files, {} types)",
            self.root.display(),
            self.files.len(),
            self.model.types.len()
        )
    }
}

fn hash_text(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

pub fn stamp_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl ProjectModel {
    pub fn new(root: &Path, frontend: Box<dyn Frontend>) -> Self {
        ProjectModel {
            root: root.to_path_buf(),
            frontend,
            files: BTreeMap::new(),
            index: HashMap::new(),
            model: Model::default(),
            unreadable: Vec::new(),
            generation: 0,
        }
    }

    pub fn frontend(&self) -> &dyn Frontend {
        self.frontend.as_ref()
    }

    /// Reads every source file of the project (`files`: all its files).
    pub fn scan(root: &Path, frontend: Box<dyn Frontend>, files: &[PathBuf]) -> Self {
        let mut pm = ProjectModel::new(root, frontend);
        // Reading and parsing are per file and pure (the frontend is `Sync`): spread over
        // threads; the map is filled in file order, so the result is the serial scan's.
        let sources = pm.frontend.source_files(root, files);
        let frontend = pm.frontend.as_ref();
        let parsed = crate::par::par_map_min(&sources, 16, |sf| {
            let bytes = std::fs::read(&sf.path).ok()?;
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            Some((
                frontend.parse(sf, &text),
                stamp_of(&sf.path),
                hash_text(&text),
            ))
        });
        for (sf, p) in sources.into_iter().zip(parsed) {
            let Some((model, stamp, hash)) = p else {
                pm.unreadable.push(sf.path);
                continue;
            };
            pm.index.insert(file_key(&sf.path), sf.path.clone());
            pm.files.insert(
                sf.path.clone(),
                FileEntry {
                    file: sf,
                    model,
                    stamp,
                    hash,
                },
            );
        }
        pm.rebuild();
        pm
    }

    /// Files the model could not read, or read with syntax errors (it
    /// still holds what the parser recovered of those).
    pub fn problem_files(&self) -> Vec<&Path> {
        self.unreadable
            .iter()
            .map(PathBuf::as_path)
            .chain(
                self.files
                    .values()
                    .filter(|e| e.model.has_errors)
                    .map(|e| e.file.path.as_path()),
            )
            .collect()
    }

    /// The text for the status bar about [`Self::problem_files`], or empty.
    pub fn problem_summary(&self) -> String {
        let n = self.problem_files().len();
        match n {
            0 => String::new(),
            1 => "1 file could not be parsed cleanly".into(),
            n => format!("{n} files could not be parsed cleanly"),
        }
    }

    /// Re-links the model after files changed.
    pub fn rebuild(&mut self) {
        let files: Vec<&FileModel> = self.files.values().map(|e| &e.model).collect();
        self.model = Model::resolve(&files);
        self.generation += 1;
    }

    fn entry_for(&self, path: &Path) -> Option<PathBuf> {
        self.index.get(&file_key(path)).cloned()
    }

    /// `path` has the text `text` now (an editor's): re-reads it when it
    /// changed.  Returns whether the model changed (it is rebuilt then).
    pub fn update_text(&mut self, path: &Path, text: &str) -> bool {
        let Some(key) = self.entry_for(path) else {
            return false;
        };
        let h = hash_text(text);
        let e = self.files.get_mut(&key).unwrap();
        if e.hash == h {
            return false;
        }
        let model = self.frontend.parse(&e.file, text);
        let e = self.files.get_mut(&key).unwrap();
        e.hash = h;
        e.stamp = None;
        let changed = e.model != model;
        e.model = model;
        if changed {
            self.rebuild();
        }
        changed
    }

    /// Notices files changed, added or removed on disk (`files`: the
    /// project's files now; `open`: files an editor has, which it keeps).
    /// Returns whether the model changed.
    pub fn refresh_from_disk(&mut self, files: &[PathBuf], open: &[PathBuf]) -> bool {
        self.refresh_from_disk_with(files, open, &stamp_of)
    }

    /// [`Self::refresh_from_disk`] with the modification times given by
    /// `stamp` (a worker thread has read them already: EXT-04).
    pub fn refresh_from_disk_with(
        &mut self,
        files: &[PathBuf],
        open: &[PathBuf],
        stamp: &dyn Fn(&Path) -> Option<SystemTime>,
    ) -> bool {
        let wanted = self.frontend.source_files(&self.root, files);
        let mut changed = false;
        let before = self.files.len();
        let wanted_keys: HashSet<String> = wanted.iter().map(|w| file_key(&w.path)).collect();
        let open_keys: HashSet<String> = open.iter().map(|o| file_key(o)).collect();
        self.files.retain(|k, _| wanted_keys.contains(&file_key(k)));
        self.index.retain(|k, _| wanted_keys.contains(k));
        changed |= self.files.len() != before;
        for sf in wanted {
            if open_keys.contains(&file_key(&sf.path)) && self.entry_for(&sf.path).is_some() {
                continue;
            }
            let stamp = stamp(&sf.path);
            if let Some(k) = self.entry_for(&sf.path)
                && self.files[&k].stamp.is_some()
                && self.files[&k].stamp == stamp
                && self.files[&k].file == sf
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&sf.path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            let h = hash_text(&text);
            if let Some(k) = self.entry_for(&sf.path)
                && self.files[&k].hash == h
                && self.files[&k].file == sf
            {
                self.files.get_mut(&k).unwrap().stamp = stamp;
                continue;
            }
            let model = self.frontend.parse(&sf, &text);
            if let Some(k) = self.entry_for(&sf.path) {
                self.files.remove(&k);
            }
            self.index.insert(file_key(&sf.path), sf.path.clone());
            self.files.insert(
                sf.path.clone(),
                FileEntry {
                    file: sf,
                    model,
                    stamp,
                    hash: h,
                },
            );
            changed = true;
        }
        if changed {
            self.rebuild();
        }
        changed
    }

    /// The file entry of `path`.
    pub fn file(&self, path: &Path) -> Option<&FileEntry> {
        self.entry_for(path).and_then(|k| self.files.get(&k))
    }

    /// The source file a module's new types go in.
    pub fn file_of_module(&self, module: &str) -> Option<PathBuf> {
        self.model.module(module).map(|m| m.file.clone())
    }
}

/// Byte offset `at` of `text` as a line and char column.
pub fn pos_of_byte(text: &str, at: usize) -> Pos {
    let at = at.min(text.len());
    let before = &text[..at];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    Pos::new(line, text[line_start..at].chars().count())
}

// ---- choosing what a diagram shows --------------------------------------------------

/// Above this many types a diagram of the whole project asks to be narrowed.
pub const PROJECT_DIAGRAM_LIMIT: usize = 150;

/// A module for a picker: its path (crate qualified), the types it holds
/// and the line to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleChoice {
    pub path: String,
    pub types: usize,
    pub label: String,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `scope` (a crate or module path) contains module `module`.
pub fn in_scope(scope: &str, module: &str) -> bool {
    module == scope
        || module
            .strip_prefix(scope)
            .is_some_and(|r| r.starts_with("::"))
}

impl Model {
    /// The project's modules that declare types, for the "Choose a module"
    /// list: `first_crate`'s first (the crate of the file being edited),
    /// then the others by name, each crate's modules in path order.  The
    /// model holds only the project's own code, so nothing else is listed.
    pub fn module_choices(&self, first_crate: Option<&str>) -> Vec<ModuleChoice> {
        let mut v: Vec<&ModuleInfo> = self.modules.iter().filter(|m| m.types > 0).collect();
        v.sort_by(|a, b| {
            let rank = |m: &ModuleInfo| {
                (
                    Some(m.crate_name.as_str()) != first_crate,
                    m.crate_name.clone(),
                )
            };
            rank(a).cmp(&rank(b)).then_with(|| a.path.cmp(&b.path))
        });
        v.into_iter()
            .map(|m| ModuleChoice {
                path: m.path.clone(),
                types: m.types,
                label: format!("{}  ({})", m.path, plural(m.types, "type", "types")),
            })
            .collect()
    }

    /// The types in `scope` (a crate or module and what is below it), or
    /// all of them.
    pub fn types_under(&self, scope: Option<&str>) -> Vec<&TypeInfo> {
        self.types
            .iter()
            .filter(|t| scope.is_none_or(|s| in_scope(s, &t.decl.module)))
            .collect()
    }

    /// The ways to narrow a diagram of `scope`: the crates (no scope) or the
    /// modules one level below it, with the types under each (the scope's
    /// own module as itself, when it declares types).
    pub fn narrowing_choices(&self, scope: Option<&str>) -> Vec<(String, usize)> {
        let depth = scope.map_or(0, |s| s.split("::").count());
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for t in self.types_under(scope) {
            let segs: Vec<&str> = t.decl.module.split("::").collect();
            let key = segs[..(depth + 1).min(segs.len())].join("::");
            *counts.entry(key).or_default() += 1;
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }
}
