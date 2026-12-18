//! CCL's procedural macros, re-exported by `ccl`:
//!
//! * `#[ccl::handlers]` on `impl Form1 { ... }`: the form's methods are its
//!   event handlers, registered under the names the `.rfm` uses
//!   (`button1_click` is `Button1Click`).
//! * `#[derive(ccl::Component)]`: a component from one struct, its
//!   published properties and events, accessors and defaults.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Data, DeriveInput, Expr, Fields, FnArg, Ident, ImplItem, ItemImpl, LitStr, Meta,
    Token, Type, parse_macro_input,
};

/// `button1_click` as a Delphi method name: `Button1Click`.
fn pascal(snake: &str) -> String {
    snake
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect()
}

/// The `T` of `&mut T`.
fn mut_ref_target(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Reference(r) if r.mutability.is_some() => Some(&r.elem),
        _ => None,
    }
}

/// The `T` of `&T`.
fn shared_ref_target(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Reference(r) if r.mutability.is_none() => Some(&r.elem),
        _ => None,
    }
}

/// Whether `ty` is `&mut dyn Canvas` (any path to `Canvas`).
fn is_canvas(ty: &Type) -> bool {
    let Some(Type::TraitObject(t)) = mut_ref_target(ty) else {
        return false;
    };
    t.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(t) if t.path.segments.last().is_some_and(|s| s.ident == "Canvas")))
}

/// A paint-time handler (`&self`, then `sender: &S` if used, `canvas:
/// &mut dyn Canvas`, `args: &mut A`): its sender and argument types.
fn paint_handler(f: &syn::ImplItemFn) -> Option<(TokenStream2, TokenStream2, bool)> {
    let mut inputs = f.sig.inputs.iter();
    let Some(FnArg::Receiver(r)) = inputs.next() else {
        return None;
    };
    if r.mutability.is_some() || r.reference.is_none() || !f.sig.generics.params.is_empty() {
        return None;
    }
    let rest: Vec<&Type> = inputs
        .filter_map(|a| {
            if let FnArg::Typed(t) = a {
                Some(&*t.ty)
            } else {
                None
            }
        })
        .collect();
    if rest.len() != f.sig.inputs.len() - 1 {
        return None;
    }
    match rest.as_slice() {
        [canvas, args] if is_canvas(canvas) => Some((
            quote!(dyn ::ccl::component::Component),
            mut_ref_target(args)?.to_token_stream(),
            false,
        )),
        [sender, canvas, args] if is_canvas(canvas) => Some((
            shared_ref_target(sender)?.to_token_stream(),
            mut_ref_target(args)?.to_token_stream(),
            true,
        )),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// #[ccl::handlers]
// ---------------------------------------------------------------------------

/// The methods of a form view (`ccl::form!`) are its event handlers:
///
/// ```ignore
/// #[ccl::handlers]
/// impl Form1 {
///     fn button1_click(&mut self, sender: &mut Button) {
///         self.Edit1().set_text("Hello");
///     }
///     fn edit1_key_press(&mut self, sender: &mut Edit, args: &mut KeyPressArgs) {}
///     fn form_create(&mut self) {}
///     #[handler("Button2_Click")]
///     fn other_name(&mut self) {}
/// }
/// ```
///
/// A handler takes `&mut self` and, if it uses them, the sender (`&mut
/// Button`, `&mut dyn Component`) and the event's arguments.  A paint-time
/// handler (`OnPaint`, `OnDrawItem`; see `ccl::ownerdraw`) takes `&self`,
/// the sender shared if it uses it, the canvas and the arguments:
///
/// ```ignore
/// fn paint_box1_paint(&self, sender: &PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {}
/// ```
///
/// Other methods are left alone, except that a method of the handler's shape
/// (`&mut self` and up to two `&mut` parameters) is a handler: a helper of
/// that shape needs `#[ccl(skip)]`.  A handler under `#[cfg(..)]` is
/// registered under the same `cfg`; an `async fn` handler is an error.
/// Generates `Form1::register_handlers(methods)` and the unit's
/// `register(methods)`; `#[ccl::handlers(no_register)]` leaves the latter out
/// (two forms in one module).
#[proc_macro_attribute]
pub fn handlers(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_handlers(attr.into(), item.into()).into()
}

/// `#[ccl::handlers]` as a function on token streams (testable without a
/// compiler invocation).
fn expand_handlers(attr: TokenStream2, item: TokenStream2) -> TokenStream2 {
    // `#[ccl::handlers]` or `#[ccl::handlers(no_register)]` (CCLCORE-20).
    let mut emit_register = true;
    if !attr.is_empty() {
        match syn::parse2::<Ident>(attr.clone()) {
            Ok(i) if i == "no_register" => emit_register = false,
            _ => {
                return syn::Error::new(
                    attr.span(),
                    "expected `#[ccl::handlers]` or `#[ccl::handlers(no_register)]`",
                )
                .to_compile_error();
            }
        }
    }
    let mut imp = match syn::parse2::<ItemImpl>(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error(),
    };
    let self_ty = imp.self_ty.clone();
    let mut regs = Vec::new();
    for item in &mut imp.items {
        let ImplItem::Fn(f) = item else { continue };
        // `#[handler("Name")]`: the name the .rfm uses, when it is not the
        // function's in PascalCase.  `#[ccl(skip)]` / `#[handler(skip)]`: a
        // helper that is not a handler.
        let mut name = None;
        let mut error = None;
        let mut skip = false;
        f.attrs.retain(|a| {
            let is_skip = |a: &Attribute| a.parse_args::<Ident>().is_ok_and(|i| i == "skip");
            if a.path().is_ident("ccl") && is_skip(a) {
                skip = true;
                return false;
            }
            if !a.path().is_ident("handler") {
                return true;
            }
            if is_skip(a) {
                skip = true;
                return false;
            }
            match a.parse_args::<LitStr>() {
                Ok(s) => name = Some(s.value()),
                Err(e) => error = Some(e),
            }
            false
        });
        if let Some(e) = error {
            return e.to_compile_error();
        }
        if skip {
            continue;
        }
        // A handler under `#[cfg(..)]` is registered under the same cfg.
        let cfgs: Vec<&Attribute> = f
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
            .collect();
        if let Some((sender, args, with_sender)) = paint_handler(f) {
            let method = &f.sig.ident;
            let name = name.unwrap_or_else(|| pascal(&method.to_string()));
            let call = if with_sender {
                quote!(<#self_ty>::#method(view, sender, canvas, args))
            } else {
                quote!(<#self_ty>::#method(view, canvas, args))
            };
            regs.push(quote! {
                #(#cfgs)*
                methods.register_paint_form(#name, |view: &#self_ty, sender: &#sender, canvas: &mut dyn ::ccl::graphics::Canvas, args: &mut #args| {
                    let _ = &sender;
                    #call
                });
            });
            continue;
        }
        let mut inputs = f.sig.inputs.iter();
        let Some(FnArg::Receiver(r)) = inputs.next() else {
            continue;
        };
        if r.mutability.is_none() || r.reference.is_none() {
            continue;
        }
        let rest: Vec<&Type> = inputs
            .filter_map(|a| {
                if let FnArg::Typed(t) = a {
                    mut_ref_target(&t.ty)
                } else {
                    None
                }
            })
            .collect();
        if rest.len() != f.sig.inputs.len() - 1
            || rest.len() > 2
            || !f.sig.generics.params.is_empty()
        {
            continue;
        }
        if let Some(a) = &f.sig.asyncness {
            return syn::Error::new(
                a.span(),
                "an event handler cannot be `async`: start the work with `self.spawn_local(async move { .. })` inside it (a helper with this shape needs `#[ccl(skip)]`)",
            )
            .to_compile_error();
        }
        let method = &f.sig.ident;
        let name = name.unwrap_or_else(|| pascal(&method.to_string()));
        let sender: TokenStream2 = rest.first().map_or_else(
            || quote!(dyn ::ccl::component::Component),
            |t| t.to_token_stream(),
        );
        let args: TokenStream2 = rest
            .get(1)
            .map_or_else(|| quote!(()), |t| t.to_token_stream());
        let call = match rest.len() {
            0 => quote!(<#self_ty>::#method(view)),
            1 => quote!(<#self_ty>::#method(view, sender)),
            _ => quote!(<#self_ty>::#method(view, sender, args)),
        };
        // A `Sender` bound error points at the user's parameter type; a
        // helper method of this shape needs `#[ccl(skip)]`.
        let span = rest.first().map_or_else(Span::call_site, |t| t.span());
        regs.push(quote_spanned! { span =>
            #(#cfgs)*
            methods.register_form(#name, |view: &mut #self_ty, sender: &mut #sender, args: &mut #args| {
                let _ = (&sender, &args);
                #call
            });
        });
    }
    let register = emit_register.then(|| {
        quote! {
            /// Registers the unit's handlers (call it before loading the form).
            pub fn register(methods: &mut ::ccl::MethodTable) {
                <#self_ty>::register_handlers(methods);
            }
        }
    });
    quote! {
        #[allow(non_snake_case, unused_variables)]
        #imp

        impl #self_ty {
            /// Registers the form's handlers under the names its `.rfm` uses.
            pub fn register_handlers(methods: &mut ::ccl::MethodTable) {
                #(#regs)*
            }
        }

        #register
    }
}

#[cfg(test)]
mod handler_tests {
    use super::*;

    fn expand(attr: &str, item: &str) -> String {
        expand_handlers(attr.parse().unwrap(), item.parse().unwrap()).to_string()
    }

    #[test]
    // CCLCORE-20
    fn skip_attribute_registers_nothing() {
        let out = expand(
            "",
            "impl F { #[ccl(skip)] fn collect(&mut self, out: &mut Vec<u8>) {} fn go(&mut self) {} }",
        );
        assert_eq!(out.matches("register_form").count(), 1, "{out}");
        assert!(!out.contains("ccl (skip)"), "{out}");
        assert!(!out.contains("\"Collect\""), "{out}");
    }

    #[test]
    // CCLCORE-20
    fn cfg_attribute_precedes_the_registration() {
        let out = expand("", "impl F { #[cfg(test)] fn go(&mut self) {} }");
        assert!(
            out.contains("# [cfg (test)] methods . register_form"),
            "{out}"
        );
    }

    #[test]
    // CCLCORE-20
    fn async_handler_is_a_compile_error() {
        let out = expand("", "impl F { async fn go(&mut self) {} }");
        assert!(out.contains("compile_error"), "{out}");
        assert!(!out.contains("register_form"), "{out}");
    }

    #[test]
    // CCLCORE-20
    fn no_register_suppresses_the_free_function() {
        let with = expand("", "impl F { fn go(&mut self) {} }");
        assert!(with.contains("pub fn register (methods"), "{with}");
        let without = expand("no_register", "impl F { fn go(&mut self) {} }");
        assert!(!without.contains("pub fn register (methods"), "{without}");
        assert!(without.contains("register_handlers"), "{without}");
        let bad = expand("whatever", "impl F {}");
        assert!(bad.contains("compile_error"), "{bad}");
    }
}

// ---------------------------------------------------------------------------
// #[derive(ccl::Component)]
// ---------------------------------------------------------------------------

/// What one `#[ccl(...)]` says.
#[derive(Default)]
struct Opts {
    class: Option<LitStr>,
    size: Option<Expr>,
    no_default: bool,
    own_component: bool,
    base: Option<&'static str>,
    property: bool,
    event: bool,
    name: Option<LitStr>,
    kind: Option<Ident>,
    default: Option<Expr>,
    dirty: Option<Expr>,
    set: Option<Ident>,
    get: Option<Ident>,
    nostore: bool,
    /// Property metadata (`#[meta(..)]` of `published!`).
    category: Option<Expr>,
    description: Option<Expr>,
    browsable: Option<Expr>,
    /// `editor = "file"|"folder"|"exe"|"file_or_folder"|"none"` and the
    /// dialog's `filter = "..."` of a path property.
    editor: Option<LitStr>,
    filter: Option<LitStr>,
    /// A key (primary) property (`#[ccl(property, key)]`).
    key: bool,
}

/// One item of `#[ccl(a, b = c)]`.
enum Item {
    Flag(Ident),
    Value(Ident, Expr),
}

impl Parse for Item {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let key: Ident = input.parse()?;
        if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            Ok(Item::Value(key, input.parse()?))
        } else {
            Ok(Item::Flag(key))
        }
    }
}

fn ident_of(e: &Expr) -> syn::Result<Ident> {
    match e {
        Expr::Path(p) if p.path.get_ident().is_some() => Ok(p.path.get_ident().unwrap().clone()),
        _ => Err(syn::Error::new(e.span(), "expected a name")),
    }
}

fn lit_of(e: &Expr) -> syn::Result<LitStr> {
    match e {
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) => Ok(s.clone()),
        _ => Err(syn::Error::new(e.span(), "expected a string")),
    }
}

fn opts(attrs: &[Attribute]) -> syn::Result<Opts> {
    let mut o = Opts::default();
    for a in attrs.iter().filter(|a| a.path().is_ident("ccl")) {
        if let Meta::Path(_) = a.meta {
            continue;
        }
        for item in a.parse_args_with(Punctuated::<Item, Token![,]>::parse_terminated)? {
            match item {
                Item::Flag(k) => match k.to_string().as_str() {
                    "control" => o.base = Some("control"),
                    "base" => o.base = Some("base"),
                    "form" => o.base = Some("form"),
                    "property" => o.property = true,
                    "event" => o.event = true,
                    "no_default" => o.no_default = true,
                    "own_component" => o.own_component = true,
                    "nostore" => o.nostore = true,
                    "key" => o.key = true,
                    other => {
                        return Err(syn::Error::new(
                            k.span(),
                            format!("unknown ccl option `{other}`"),
                        ));
                    }
                },
                Item::Value(k, v) => match k.to_string().as_str() {
                    "class" => o.class = Some(lit_of(&v)?),
                    "size" => o.size = Some(v),
                    "name" => o.name = Some(lit_of(&v)?),
                    "kind" => o.kind = Some(ident_of(&v)?),
                    "default" => o.default = Some(v),
                    "dirty" => o.dirty = Some(v),
                    "set" => o.set = Some(ident_of(&v)?),
                    "get" => o.get = Some(ident_of(&v)?),
                    "category" => o.category = Some(v),
                    "description" => o.description = Some(v),
                    "browsable" => o.browsable = Some(v),
                    "editor" => {
                        let l = lit_of(&v)?;
                        if !matches!(
                            l.value().as_str(),
                            "file" | "folder" | "exe" | "file_or_folder" | "none"
                        ) {
                            return Err(syn::Error::new(
                                l.span(),
                                "editor is \"file\", \"folder\", \"exe\", \"file_or_folder\" or \"none\"",
                            ));
                        }
                        o.editor = Some(l);
                    }
                    "filter" => o.filter = Some(lit_of(&v)?),
                    other => {
                        return Err(syn::Error::new(
                            k.span(),
                            format!("unknown ccl option `{other}`"),
                        ));
                    }
                },
            }
        }
    }
    Ok(o)
}

/// The last segment of a type's path (`Vec` for `Vec<String>`), and its
/// first generic argument's.
fn type_names(ty: &Type) -> (String, Option<String>) {
    let Type::Path(p) = ty else {
        return (String::new(), None);
    };
    let Some(last) = p.path.segments.last() else {
        return (String::new(), None);
    };
    let arg = match &last.arguments {
        syn::PathArguments::AngleBracketed(a) => a.args.first().and_then(|g| {
            if let syn::GenericArgument::Type(t) = g {
                Some(type_names(t).0)
            } else {
                None
            }
        }),
        _ => None,
    };
    (last.ident.to_string(), arg)
}

/// The first generic argument of a type's last segment (`String` of
/// `Vec<String>`), as written.
fn first_type_arg(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    match &p.path.segments.last()?.arguments {
        syn::PathArguments::AngleBracketed(a) => a.args.first().and_then(|g| {
            if let syn::GenericArgument::Type(t) = g {
                Some(t)
            } else {
                None
            }
        }),
        _ => None,
    }
}

/// The property kind a field's type has.
fn infer_kind(ty: &Type) -> Option<&'static str> {
    let (outer, inner) = type_names(ty);
    Some(match (outer.as_str(), inner.as_deref()) {
        ("i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "isize" | "usize", _) => {
            "Int"
        }
        ("f32" | "f64", _) => "Float",
        ("bool", _) => "Bool",
        ("String", _) => "Str",
        ("Color", _) => "Color",
        ("ShortCut", _) => "ShortCut",
        ("Vec", Some("String")) => "Strings",
        ("Option", Some("ComponentId")) => "Ref",
        ("EnumSet", _) => "Set",
        _ => return None,
    })
}

/// `Field::new`-style default for a base: a control base of `size`.
fn base_default(kind: &str, size: &Option<Expr>) -> TokenStream2 {
    match (kind, size) {
        ("control", Some(s)) => {
            quote!({ let (w, h) = #s; ::ccl::controls::ControlBase::with_size(w, h) })
        }
        _ => quote!(::std::default::Default::default()),
    }
}

/// A component from one struct:
///
/// ```ignore
/// #[derive(Debug, ccl::Component)]
/// #[ccl(class = "Gauge", size = (160, 22))]
/// pub struct Gauge {
///     #[ccl(control)] ctl: ControlBase,
///     #[ccl(property, default = 100, dirty = Dirty::PAINT)] max: i32,
///     #[ccl(property, set = set_value, default = 40)] value: i32,
///     #[ccl(property, kind = Ident)] style: GaugeStyle,
///     #[ccl(event)] on_full: Event<()>,
/// }
/// ```
///
/// Generates the component plumbing (`impl_component!`), `max()` /
/// `set_max(v)` (the setter marks the control `dirty`; with `set = f` the
/// property is managed by hand and has no generated accessors), the published
/// properties (`Max`, `Value`, `OnFull`), `Default` (`no_default` to write
/// it yourself) and an empty `impl Component` (`own_component` to write
/// it yourself).  Kinds come from the field types (`i32` is `Int`,
/// `String` `Str`, `Color`, `bool`, `Vec<String>` `Strings`, ...); other
/// types say `kind = Ident` (a `ccl_enum!`) or another kind.
/// `category = "Layout"`, `description = "..."`, `browsable = false` and the
/// flag `key` (a key property, first for a binder), `editor = "file"`
/// (`"folder"`, `"exe"`, `"file_or_folder"`, or `"none"` for plain text)
/// with an optional `filter = "Name (*.x)|*.x"` (a "..." file or folder
/// button in the Object Inspector) give the property grid metadata (`ccl::reflect::PropMeta`, read with
/// CCL's feature `prop-meta`).
#[proc_macro_derive(Component, attributes(ccl))]
pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match derive(&input) {
        Ok(t) => t.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

fn derive(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let top = opts(&input.attrs)?;
    let class = top
        .class
        .clone()
        .unwrap_or_else(|| LitStr::new(&name.to_string(), name.span()));
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            "ccl::Component cannot be derived for a generic struct (components are created by class name)",
        ));
    }
    let Data::Struct(s) = &input.data else {
        return Err(syn::Error::new(
            Span::call_site(),
            "ccl::Component is derived for structs",
        ));
    };
    let Fields::Named(fields) = &s.fields else {
        return Err(syn::Error::new(
            Span::call_site(),
            "ccl::Component needs named fields",
        ));
    };

    // The base first: a setter marks it dirty whichever field comes first.
    let mut base: Option<(Ident, &'static str)> = None;
    for f in &fields.named {
        if let Some(kind) = opts(&f.attrs)?.base {
            let field = f.ident.clone().unwrap();
            if base.is_some() {
                return Err(syn::Error::new(
                    field.span(),
                    "only one base (control, form or base) field",
                ));
            }
            base = Some((field, kind));
        }
    }
    let mut accessors = Vec::new();
    let mut published = Vec::new();
    let mut defaults = Vec::new();
    for f in &fields.named {
        let field = f.ident.clone().unwrap();
        let ty = &f.ty;
        let o = opts(&f.attrs)?;
        if let Some(kind) = o.base {
            let d = base_default(kind, &top.size);
            defaults.push(quote!(#field: #d));
            continue;
        }
        let default = o.default.as_ref().map_or_else(
            || quote!(::std::default::Default::default()),
            |d| quote!(::std::convert::Into::into(#d)),
        );
        defaults.push(quote!(#field: #default));
        let pub_name = match &o.name {
            Some(n) => n.parse::<Ident>()?,
            None => {
                // CCLCORE-21: a raw identifier (`r#type`) gives `Type`; an unusable name is an error, not a panic.
                use syn::ext::IdentExt;
                let plain = field.unraw().to_string();
                syn::parse_str::<Ident>(&pascal(&plain)).map_err(|_| {
                    syn::Error::new(
                        field.span(),
                        "cannot make a property name from this field: give one with #[ccl(name = \"...\")]",
                    )
                })?
            }
        };
        if o.event {
            published.push(quote!(#pub_name: Event (#field);));
            continue;
        }
        if !o.property {
            continue;
        }
        let kind = match (&o.kind, infer_kind(ty)) {
            (Some(k), _) => k.clone(),
            (None, Some(k)) => Ident::new(k, field.span()),
            (None, None) => {
                return Err(syn::Error::new(
                    ty.span(),
                    "say this property's kind: #[ccl(property, kind = Ident)] (or Int, Str, Set, Color, ...)",
                ));
            }
        };
        let mut flag = if o.nostore {
            quote!(#[nostore])
        } else {
            quote!()
        };
        let mut meta = Vec::new();
        if let Some(c) = &o.category {
            meta.push(quote!(category = #c));
        }
        if let Some(d) = &o.description {
            meta.push(quote!(description = #d));
        }
        if let Some(b) = &o.browsable {
            meta.push(quote!(browsable = #b));
        }
        if let Some(e) = &o.editor {
            meta.push(quote!(editor = #e));
        }
        if let Some(e) = &o.filter {
            meta.push(quote!(filter = #e));
        }
        if o.key {
            meta.push(quote!(key = true));
        }
        if !meta.is_empty() {
            flag = quote!(#flag #[meta(#(#meta),*)]);
        }
        let setter = o
            .set
            .clone()
            .unwrap_or_else(|| format_ident!("set_{}", field));
        let getter = o.get.clone();
        match &getter {
            Some(g) => published
                .push(quote!(#flag #pub_name: #kind { get(s) s.#g(); set(s, v) s.#setter(v); };)),
            None => published.push(quote!(#flag #pub_name: #kind (#field, #setter);)),
        }
        // A custom setter: the property is managed by hand (accessors too).
        if getter.is_none() && o.set.is_none() {
            accessors.push(match (type_names(ty).0.as_str(), first_type_arg(ty)) {
                ("String", _) => quote!(pub fn #field(&self) -> &str { &self.#field }),
                ("Vec", Some(i)) => quote!(pub fn #field(&self) -> &[#i] { &self.#field }),
                _ => {
                    quote!(pub fn #field(&self) -> #ty { ::std::clone::Clone::clone(&self.#field) })
                }
            });
        }
        if o.set.is_none() {
            let mark = match (&base, &o.dirty) {
                (Some((b, "control")), Some(d)) => {
                    quote!(self.#b.mark_dirty({ use ::ccl::controls::Dirty; #d });)
                }
                (Some((b, "form")), Some(d)) => {
                    quote!(self.#b.ctl.mark_dirty({ use ::ccl::controls::Dirty; #d });)
                }
                _ => quote!(),
            };
            let arg = if type_names(ty).0 == "String" {
                quote!(impl ::std::convert::Into<String>)
            } else {
                quote!(#ty)
            };
            accessors.push(quote! {
                pub fn #setter(&mut self, v: #arg) {
                    let v: #ty = ::std::convert::Into::into(v);
                    if self.#field != v {
                        self.#field = v;
                        #mark
                    }
                }
            });
        }
    }
    let Some((base, kind)) = base else {
        return Err(syn::Error::new(
            Span::call_site(),
            "mark the base field: #[ccl(control)] ctl: ControlBase, #[ccl(base)] base: ComponentBase or #[ccl(form)] form: FormBase",
        ));
    };
    let plumbing = match kind {
        "control" => quote!(::ccl::impl_component!(#name, class = #class, control = #base);),
        "form" => quote!(::ccl::impl_component!(#name, class = #class, form = #base);),
        _ => quote!(::ccl::impl_component!(#name, class = #class, base = #base);),
    };
    let base_path = if kind == "form" {
        quote!(#base.ctl)
    } else {
        quote!(#base)
    };
    let default = (!top.no_default).then(|| {
        quote! {
            impl ::std::default::Default for #name {
                fn default() -> Self {
                    #name { #(#defaults,)* }
                }
            }
        }
    });
    let component =
        (!top.own_component).then(|| quote!(impl ::ccl::component::Component for #name {}));
    Ok(quote! {
        #plumbing
        #[allow(non_snake_case, dead_code)]
        impl #name {
            #(#accessors)*
        }
        ::ccl::published! {
            impl #name {
                @base #base_path;
                #(#published)*
            }
        }
        #default
        #component
    })
}

#[cfg(test)]
mod derive_tests {
    use super::*;

    #[test]
    // CCLCORE-21
    fn generic_struct_is_refused() {
        let input: DeriveInput = syn::parse_quote!(
            #[ccl(class = "G", control)]
            struct G<T> {
                x: T,
            }
        );
        let e = derive(&input).unwrap_err().to_string();
        assert!(e.contains("generic"), "{e}");
    }

    #[test]
    // CCLCORE-21
    fn raw_identifier_field_does_not_panic() {
        let input: DeriveInput = syn::parse_quote!(
            struct R {
                #[ccl(property)]
                r#type: i32,
            }
        );
        // Whatever else the derive says about this struct, it must not panic.
        let _ = derive(&input);
        assert_eq!(pascal("type"), "Type");
    }
}
