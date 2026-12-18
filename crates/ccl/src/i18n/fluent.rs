//! Fluent catalogs through the `fluent-bundle` crate (feature
//! `i18n-fluent`): plurals and selectors by the Fluent rules of the
//! culture, terms, attributes.  Messages are looked up by id and by the
//! [`ftl_key`](super::catalog::ftl_key) of the English text, the ids the
//! extractor writes.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};

use super::catalog::{Catalog, ftl_key};

/// A culture's `.ftl` resources in a `FluentBundle`.
pub struct FluentCatalog {
    bundle: FluentBundle<FluentResource>,
}

impl std::fmt::Debug for FluentCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FluentCatalog")
    }
}

impl FluentCatalog {
    /// A catalog of `culture` (`de-DE`) from `.ftl` text; the parse errors
    /// as text.
    pub fn parse(culture: &str, text: &str) -> Result<FluentCatalog, String> {
        let lang: unic_langid::LanguageIdentifier = culture
            .parse()
            .or_else(|_| "en".parse())
            .map_err(|e| format!("{e}"))?;
        let res = FluentResource::try_new(text.to_string()).map_err(|(_, errs)| {
            errs.iter()
                .map(|e| format!("{e:?}"))
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        let mut bundle = FluentBundle::new(vec![lang]);
        bundle.set_use_isolating(false);
        bundle.add_resource(res).map_err(|errs| {
            errs.iter()
                .map(|e| format!("{e:?}"))
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        Ok(FluentCatalog { bundle })
    }

    fn run(&self, id: &str, args: &[(&str, String)]) -> Option<String> {
        let msg = self
            .bundle
            .get_message(id)
            .or_else(|| self.bundle.get_message(&ftl_key(id)))?;
        let pattern = msg.value()?;
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            // A number (plural selectors) only when it reads back the same:
            // "007", "1.50" and "NaN" stay the text they are.
            match v
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && n.to_string() == *v)
            {
                Some(n) => fa.set(*k, FluentValue::from(n)),
                None => fa.set(*k, FluentValue::from(v.as_str())),
            }
        }
        let mut errors = Vec::new();
        Some(
            self.bundle
                .format_pattern(
                    pattern,
                    if args.is_empty() { None } else { Some(&fa) },
                    &mut errors,
                )
                .into_owned(),
        )
    }
}

impl Catalog for FluentCatalog {
    fn get(&self, context: Option<&str>, id: &str) -> Option<String> {
        context
            .and_then(|c| self.run(&ftl_key(c), &[]))
            .or_else(|| self.run(id, &[]))
    }
    fn format(&self, id: &str, args: &[(&str, String)]) -> Option<String> {
        self.run(id, args)
    }
    fn plural(&self, id: &str, _plural: &str, n: i64) -> Option<String> {
        self.run(id, &[("n", n.to_string()), ("count", n.to_string())])
    }
}
