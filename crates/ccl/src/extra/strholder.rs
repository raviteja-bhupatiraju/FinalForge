//! `StrHolder` and `MultiStringHolder` (JVCL): string lists kept on the
//! form (SQL, templates, messages), designed with the strings editor.

use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::strings::Strings;

/// `StrHolder`: one string list.
#[derive(Debug, Default)]
pub struct StrHolder {
    pub(crate) base: ComponentBase,
    strings: Strings,
    pub on_change: Event<()>,
}

impl StrHolder {
    /// `Strings`.
    pub fn strings(&self) -> &Strings {
        &self.strings
    }
    pub fn strings_mut(&mut self) -> &mut Strings {
        &mut self.strings
    }
    /// The lines as one text.
    pub fn text(&self) -> String {
        self.strings.text()
    }
    /// Replaces the lines and fires `OnChange`.
    pub fn set_strings(&mut self, app: &mut crate::app::App, lines: Vec<String>) {
        self.strings.set_from_vec(lines);
        crate::fire!(self.on_change, app, self, &mut ());
    }
}

crate::impl_component!(StrHolder, class = "StrHolder", base = base);
impl Component for StrHolder {}
crate::published! {
    impl StrHolder {
        @base base;
        Strings: Strings { get(s) s.strings.to_vec(); set(s, v) s.strings.set_from_vec(v); }
        OnChange: Event (on_change);
    }
}

/// A named list of `MultiStringHolder.MultipleStrings`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NamedStrings {
    pub name: String,
    pub strings: Vec<String>,
}

impl CollectionItem for NamedStrings {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "Strings".into()
        } else {
            self.name.clone()
        }
    }
}

crate::published! {
    impl NamedStrings {
        Name: Str (name);
        Strings: Strings { get(s) s.strings.clone(); set(s, v) s.strings = v; }
    }
}

/// `MultiStringHolder`: string lists by name.
#[derive(Debug, Default)]
pub struct MultiStringHolder {
    pub(crate) base: ComponentBase,
    multiple_strings: Collection<NamedStrings>,
}

impl MultiStringHolder {
    /// `MultipleStrings`.
    pub fn multiple_strings(&self) -> &Collection<NamedStrings> {
        &self.multiple_strings
    }
    pub fn multiple_strings_mut(&mut self) -> &mut Collection<NamedStrings> {
        &mut self.multiple_strings
    }
    /// `StringsByName` (case-insensitive).
    pub fn strings_by_name(&self, name: &str) -> Option<&[String]> {
        self.multiple_strings
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| s.strings.as_slice())
    }
    /// The list `name`, made when missing.
    pub fn strings_by_name_mut(&mut self, name: &str) -> &mut Vec<String> {
        let i = match self
            .multiple_strings
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
        {
            Some(i) => i,
            None => {
                self.multiple_strings.add().name = name.to_string();
                self.multiple_strings.len() - 1
            }
        };
        &mut self
            .multiple_strings
            .get_mut(i)
            .expect("just found")
            .strings
    }
}

crate::impl_component!(MultiStringHolder, class = "MultiStringHolder", base = base);
impl Component for MultiStringHolder {}
crate::published! {
    impl MultiStringHolder {
        @base base;
        MultipleStrings: Collection (multiple_strings);
    }
}
