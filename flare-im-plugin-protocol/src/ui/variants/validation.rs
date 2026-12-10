//! Publication rules for contribution variants.
use super::*;
use crate::{ProtocolError, Result};

impl UiContribution {
    /// The publication rules of variants and the catalog-only fields:
    /// - `variant` and `upgrade` are set by Core only, and `bundle` belongs
    ///   to a variant: none of the three in a manifest;
    /// - at most [`MAX_UI_VARIANTS`] variants with unique valid ids, each
    ///   with valid `requires` that state at least what its content uses
    ///   beyond the base vocabulary ([`UiContributionVariant::missing_requires`]);
    /// - a bundle only on a page, composer-action or message-content
    ///   variant, with `requires.bundle` only for a bundle of that id;
    /// - the last card variant uses only version 1 vocabulary;
    /// - `minClient` builds at most `i64::MAX`.
    ///
    /// Each expansion is then checked like any contribution by the manifest.
    pub(crate) fn validate_variants(&self) -> Result<()> {
        let refuse = |reason: &'static str| Err(ProtocolError::Denied(reason));
        if self.variant.is_some() || self.upgrade.is_some() || self.bundle.is_some() {
            return refuse("catalog-only contribution field in a manifest");
        }
        if self
            .min_client
            .values()
            .any(|build| *build > i64::MAX as u64)
        {
            return refuse("invalid contribution minClient");
        }
        if self.variants.len() > MAX_UI_VARIANTS {
            return refuse("too many contribution variants");
        }
        let bundle_kind = matches!(
            self.kind,
            UiContributionKind::Page
                | UiContributionKind::ComposerAction
                | UiContributionKind::MessageContent
        );
        let mut ids = BTreeSet::new();
        for variant in &self.variants {
            let valid_id = !variant.id.is_empty()
                && variant.id.len() <= 32
                && variant
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
            if !valid_id || !ids.insert(variant.id.as_str()) || !variant.requires.is_valid() {
                return refuse("invalid contribution variant");
            }
            match (&variant.bundle, &variant.requires.bundle) {
                (Some(bundle), needed)
                    if bundle_kind
                        && bundle.is_valid()
                        && needed.as_ref().is_none_or(|n| n.id == bundle.id) => {}
                (None, None) => {}
                _ => return refuse("invalid contribution variant bundle"),
            }
            if !variant.missing_requires(self).is_empty() {
                return refuse("contribution variant requires less than it uses");
            }
        }
        if self.kind == UiContributionKind::MessageContent {
            let needs = if let Some(last) = self.variants.last() {
                let mut needs = self.expand(last).used_requires();
                needs.union(&last.requires);
                needs
            } else {
                self.used_requires()
            };
            if !needs.beyond(&base_vocabulary()).is_empty() {
                return refuse("last message card variant must use only vocabulary 1");
            }
        }
        Ok(())
    }
}
