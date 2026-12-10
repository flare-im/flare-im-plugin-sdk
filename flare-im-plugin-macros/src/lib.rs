use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::{DeriveInput, ImplItem, Item, ItemImpl, LitStr, parse_macro_input};

mod errors;
mod generate;
mod parse;

#[proc_macro_attribute]
pub fn api(args: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as parse::ApiArgs);
    let item = parse_macro_input!(item as ItemImpl);
    expand(generate::api(args, item))
}

/// Build the contract from the same source file as the server's `#[api]` impl.
#[proc_macro]
pub fn api_contract(input: TokenStream) -> TokenStream {
    let source = parse_macro_input!(input as LitStr);
    expand(contract(source))
}

fn contract(source: LitStr) -> syn::Result<Tokens> {
    let file = proc_macro::Span::call_site()
        .local_file()
        .ok_or_else(|| syn::Error::new(source.span(), "expected a local Rust source file"))?;
    let path = file.with_file_name(source.value());
    let text = std::fs::read_to_string(&path).map_err(|e| syn::Error::new(source.span(), e))?;
    let mut apis = syn::parse_file(&text)?
        .items
        .into_iter()
        .filter_map(|item| {
            let Item::Impl(item) = item else { return None };
            let attribute = item.attrs.iter().find(|attribute| {
                attribute
                    .path()
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "api")
            })?;
            let args = if matches!(attribute.meta, syn::Meta::Path(_)) {
                Ok(parse::ApiArgs::default())
            } else {
                attribute.parse_args()
            };
            Some(args.map(|args| (args, item)))
        });
    let (args, mut item) = apis
        .next()
        .ok_or_else(|| syn::Error::new(source.span(), "expected an #[api] impl"))??;
    if apis.next().is_some() {
        return Err(syn::Error::new(source.span(), "expected one #[api] impl"));
    }
    let routes = parse::routes(&mut item)?;
    let metadata = generate::metadata(
        &args,
        &routes,
        &item.self_ty,
        &quote!(::flare_im_plugin_sdk_protocol),
        &quote!(::schemars),
    );
    Ok(quote! {
        const _: &str = include_str!(#source);
        #metadata
    })
}

#[proc_macro_derive(PathParams, attributes(serde))]
pub fn path_params(input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as DeriveInput);
    expand(generate::path_params(item))
}

/// Declare typed business rejections in a contract crate without the server kit.
#[proc_macro]
pub fn plugin_error(input: TokenStream) -> TokenStream {
    let declaration = parse_macro_input!(input as errors::Declaration);
    declaration.expand().into()
}

fn expand(result: syn::Result<Tokens>) -> TokenStream {
    result
        .unwrap_or_else(|error| error.into_compile_error())
        .into()
}

fn return_type(method: &syn::ImplItemFn) -> syn::Result<&syn::Type> {
    let syn::ReturnType::Type(_, ty) = &method.sig.output else {
        return Err(syn::Error::new_spanned(
            &method.sig,
            "expected Result<T, PluginError>",
        ));
    };
    let syn::Type::Path(path) = ty.as_ref() else {
        return Err(syn::Error::new_spanned(
            ty,
            "expected Result<T, PluginError>",
        ));
    };
    path.path
        .segments
        .last()
        .filter(|segment| segment.ident == "Result")
        .and_then(|segment| match &segment.arguments {
            syn::PathArguments::AngleBracketed(args) => args.args.first(),
            _ => None,
        })
        .and_then(|arg| match arg {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        })
        .ok_or_else(|| syn::Error::new_spanned(ty, "expected Result<T, PluginError>"))
}

fn route_methods(item: &mut ItemImpl) -> impl Iterator<Item = &mut syn::ImplItemFn> {
    item.items.iter_mut().filter_map(|item| match item {
        ImplItem::Fn(method) => Some(method),
        _ => None,
    })
}
