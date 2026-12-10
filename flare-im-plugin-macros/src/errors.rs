use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Ident, LitBool, LitInt, LitStr, Token, Visibility, braced, parenthesized,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

pub(crate) struct Declaration {
    visibility: Visibility,
    name: Ident,
    entries: Punctuated<Entry, Token![,]>,
}

struct Entry {
    variant: Ident,
    wire: LitStr,
    code: LitStr,
    status: LitInt,
    retryable: LitBool,
    messages: Punctuated<Message, Token![,]>,
}

struct Message {
    locale: LitStr,
    text: LitStr,
}

impl Parse for Declaration {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let visibility = input.parse()?;
        input.parse::<Token![enum]>()?;
        let name = input.parse()?;
        let entries;
        braced!(entries in input);
        Ok(Self {
            visibility,
            name,
            entries: entries.parse_terminated(Entry::parse, Token![,])?,
        })
    }
}

impl Parse for Entry {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let variant = input.parse()?;
        input.parse::<Token![=]>()?;
        let value;
        parenthesized!(value in input);
        let wire = value.parse()?;
        value.parse::<Token![,]>()?;
        let code = value.parse()?;
        value.parse::<Token![,]>()?;
        let status: LitInt = value.parse()?;
        if !(400..=599).contains(&status.base10_parse::<u16>()?) {
            return Err(syn::Error::new(status.span(), "expected status 400..=599"));
        }
        value.parse::<Token![,]>()?;
        let retryable = value.parse()?;
        value.parse::<Token![,]>()?;
        let messages;
        braced!(messages in value);
        let messages = messages.parse_terminated(Message::parse, Token![,])?;
        if messages.is_empty() || !value.is_empty() {
            return Err(value.error("expected a nonempty locale table"));
        }
        Ok(Self {
            variant,
            wire,
            code,
            status,
            retryable,
            messages,
        })
    }
}

impl Parse for Message {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let locale = input.parse()?;
        input.parse::<Token![=>]>()?;
        Ok(Self {
            locale,
            text: input.parse()?,
        })
    }
}

impl Declaration {
    pub fn expand(&self) -> TokenStream {
        let Self {
            visibility,
            name,
            entries,
        } = self;
        let variants = entries.iter().map(|entry| &entry.variant);
        let internal_codes = entries
            .iter()
            .map(|Entry { variant, wire, .. }| quote!(Self::#variant => #wire));
        let http_codes = entries.iter().map(
            |Entry {
                 variant,
                 code,
                 status,
                 retryable,
                 ..
             }| { quote!(Self::#variant => (#code, #status, #retryable)) },
        );
        let variants_with_serde = entries
            .iter()
            .map(|Entry { variant, wire, .. }| quote!(#[serde(rename = #wire)] #variant));
        let declarations = entries.iter().map(
            |Entry {
                 variant, messages, ..
             }| {
                let localized = messages
                    .iter()
                    .map(|Message { locale, text }| quote!((#locale.into(), #text.into())));
                quote!({
                    let (code, status, retryable) = Self::#variant.http();
                    ::flare_im_plugin_sdk_protocol::manifest::PluginErrorDeclaration {
                        code: code.into(), status, retryable,
                        messages: [#(#localized),*].into(),
                    }
                })
            },
        );
        quote! {
            #[derive(Debug, Clone, Copy, PartialEq, Eq, ::serde::Serialize, ::serde::Deserialize, ::schemars::JsonSchema)]
            #visibility enum #name { #(#variants_with_serde),* }

            impl #name {
                pub const ALL: &[Self] = &[#(Self::#variants),*];

                pub const fn as_str(self) -> &'static str {
                    match self { #(#internal_codes),* }
                }

                pub const fn http(self) -> (&'static str, u16, bool) {
                    match self { #(#http_codes),* }
                }

                pub fn declarations() -> Vec<::flare_im_plugin_sdk_protocol::manifest::PluginErrorDeclaration> {
                    vec![#(#declarations),*]
                }
            }
        }
    }
}
