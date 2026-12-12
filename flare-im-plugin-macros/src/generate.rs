use crate::parse::{self, ApiArgs, Extractor, Method, Route};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, ItemImpl, LitStr, Type};

pub(crate) fn api(args: ApiArgs, mut item: ItemImpl) -> syn::Result<TokenStream> {
    let kit = args.kit.as_ref().ok_or_else(|| {
        syn::Error::new(
            proc_macro2::Span::call_site(),
            "expected kit = <fn(KitRefusal) -> PluginError>: the plugin's declared error for each refusal the kit raises",
        )
    })?;
    let routes = parse::routes(&mut item)?;
    let api_type = &item.self_ty;
    let meta = metadata(
        &args,
        &routes,
        api_type,
        &quote!(flare_plugin::protocol),
        &quote!(flare_plugin::__private::schemars),
    );
    let namespace = namespace(&args, api_type);
    let ids = routes.iter().map(|route| operation_id(&namespace, route));
    let descriptors = routes.iter().map(|route| {
        let id = operation_id(&namespace, route);
        let audience = format_ident!(
            "{}",
            match route.identity() {
                Extractor::Staff => "Staff",
                Extractor::System => "System",
                _ => "User",
            }
        );
        let body = route.max_body.as_ref().map_or(
            quote!(flare_plugin::http::DEFAULT_MAX_BODY_BYTES),
            |limit| quote!(#limit),
        );
        let replay = if route.current_view {
            quote!(CurrentView)
        } else if route.method.is_query() || route.method == Method::System {
            quote!(None)
        } else {
            quote!(Original)
        };
        let params = &route.params;
        let repository_ledger = route.repository_ledger;
        quote!(flare_plugin::http::Route {
            operation: #id,
            audience: flare_plugin::http::Audience::#audience,
            max_body_bytes: #body,
            replay: flare_plugin::http::Replay::#replay,
            repository_ledger: #repository_ledger,
            path_params: &[#(#params),*],
        })
    });
    let dispatch = routes.iter().map(|route| dispatch(&namespace, route));
    Ok(quote! {
        #item
        #meta
        #[flare_plugin::__private::tonic::async_trait]
        impl flare_plugin::http::HttpApi for #api_type {
            const OPERATIONS: &'static [&'static str] = &[#(#ids),*];
            const ROUTES: &'static [flare_plugin::http::Route] = &[#(#descriptors),*];
            async fn invoke(
                &self,
                operation: &str,
                call: flare_plugin::http::Call,
            ) -> flare_plugin::http::Result<flare_plugin::__private::serde_json::Value> {
                match operation {
                    #(#dispatch)*
                    _ => Err(flare_plugin::KitError::Invalid.into()),
                }
            }
            fn kit(__flare_refusal: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
                #kit(__flare_refusal)
            }
        }
    })
}

fn dispatch(namespace: &LitStr, route: &Route) -> TokenStream {
    let id = operation_id(namespace, route);
    let method = &route.function;
    let handler = if route.receiver {
        quote!(self.#method)
    } else {
        quote!(Self::#method)
    };
    let split = route
        .arguments
        .iter()
        .any(|arg| arg.kind == Extractor::Path);
    let args = route.arguments.iter().map(|arg| match arg.kind {
        Extractor::User => quote!(call.user()?),
        Extractor::Staff => quote!(call.staff()?),
        Extractor::System => quote!(call.system()?),
        Extractor::Path => quote!(call.path()?),
        Extractor::Query => quote!(call.query(#split)?),
        Extractor::Json => quote!(call.json(#split)?),
    });
    let output = &route.output;
    quote! {
        #id => {
            let value: #output = #handler(#(#args),*).await.map_err(flare_plugin::PluginError::from)?;
            Ok(flare_plugin::error::encode(&value)?)
        }
    }
}

pub(crate) fn metadata(
    args: &ApiArgs,
    routes: &[Route],
    api_type: &Type,
    protocol: &TokenStream,
    schemars: &TokenStream,
) -> TokenStream {
    let namespace = namespace(args, api_type);
    let constants = routes.iter().map(|route| {
        let id = operation_id(&namespace, route);
        let constant = format_ident!("{}", route.function.to_string().to_ascii_uppercase());
        quote!(pub const #constant: &str = #id;)
    });
    let operations = routes
        .iter()
        .map(|route| declaration(route, protocol, schemars));
    let lists = [
        "OPERATIONS",
        "USER_OPERATIONS",
        "ADMIN_OPERATIONS",
        "SYSTEM_OPERATIONS",
        "QUERY_OPERATIONS",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, name)| {
        let name = format_ident!("{name}");
        let ids = routes
            .iter()
            .filter(|route| match index {
                0 => true,
                1 => route.identity() == Extractor::User,
                2 => route.identity() == Extractor::Staff,
                3 => route.method == Method::System,
                _ => route.method.is_query(),
            })
            .map(|route| operation_id(&namespace, route));
        quote!(pub const #name: &[&str] = &[#(#ids),*];)
    });
    let errors = args
        .errors
        .as_ref()
        .map_or(quote!(Vec::new()), |path| quote!(#path()));
    let fields = routes.iter().filter(|route| !route.params.is_empty()).map(|route| {
        let argument = route.arguments.iter().find(|arg| arg.kind == Extractor::Path)
            .or_else(|| route.arguments.iter().find(|arg| arg.payload.is_some()));
        let ty = argument.and_then(|arg| arg.payload.as_ref());
        let params = &route.params;
        quote! {
            const _: () = {
                #(assert!(<#ty>::has_path_field(#params), concat!("missing required string path field ", #params));)*
            };
        }
    });
    quote! {
        #(#constants)*
        #(#lists)*
        #(#fields)*
        pub fn api_operations() -> Vec<#protocol::manifest::PluginOperation> {
            vec![#(#operations),*]
        }
        pub fn api_errors() -> Vec<#protocol::manifest::PluginErrorDeclaration> { #errors }
    }
}

fn declaration(route: &Route, protocol: &TokenStream, schemars: &TokenStream) -> TokenStream {
    let route_id = &route.id;
    let path = &route.path;
    let audience = if route.staff {
        quote!(Staff)
    } else {
        quote!(User)
    };
    let method = route.method.ident();
    let max_body = route
        .max_body
        .as_ref()
        .map_or(quote!(None), |limit| quote!(Some(#limit)));
    let binding = if route.method == Method::System {
        quote!(None)
    } else {
        quote!(Some(#protocol::manifest::HttpBinding {
            method: #protocol::manifest::HttpMethod::#method,
            audience: #protocol::manifest::HttpAudience::#audience,
            path: #path.into(), max_body_bytes: #max_body,
        }))
    };
    let inputs = route
        .arguments
        .iter()
        .filter_map(|arg| arg.payload.as_ref())
        .collect::<Vec<_>>();
    let input = match inputs.as_slice() {
        [] => quote!(#schemars::json_schema!({"type":"object"}).to_value()),
        [ty] => quote!(#schemars::schema_for!(#ty).to_value()),
        [left, right] => merge_schema(left, right, schemars),
        _ => unreachable!("route extractor count already checked"),
    };
    let output = &route.output;
    let permissions = route.permissions.elems.iter();
    let host = route.host.elems.iter();
    quote! {
        #protocol::manifest::PluginOperation {
            id: #route_id.into(), input_schema: #input,
            output_schema: #schemars::schema_for!(#output).to_value(),
            http: #binding,
            permission_ids: vec![#(#permissions.into()),*],
            host_capabilities: [#(#host),*].into_iter().map(|name: &str| {
                #protocol::resource::HostCapability::parse(name).expect("valid host capability in route declaration")
            }).collect(),
            idempotent: true, timeout_ms: 10_000, owner_scoped: false,
            transient: false, sealed: None,
        }
    }
}

fn merge_schema(left: &Type, right: &Type, schemars: &TokenStream) -> TokenStream {
    quote!({
        let mut left = #schemars::schema_for!(#left).to_value();
        let mut right = #schemars::schema_for!(#right).to_value();
        for key in ["properties", "$defs"] {
            if let Some(fields) = right.get_mut(key).and_then(|value| value.as_object_mut()) {
                if left.get(key).is_none() { left[key] = #schemars::json_schema!({}).to_value(); }
                let combined = left[key].as_object_mut().expect("object input schema");
                for (name, schema) in std::mem::take(fields) {
                    if let Some(previous) = combined.insert(name, schema.clone()) {
                        assert_eq!(previous, schema, "conflicting schemas in combined input");
                    }
                }
            }
        }
        if let Some(required) = right.get_mut("required").and_then(|value| value.as_array_mut()) {
            if left.get("required").is_none() { left["required"] = #schemars::json_schema!({}).to_value(); left["required"] = std::mem::take(required).into(); }
            else { left["required"].as_array_mut().expect("required fields").append(required); }
        }
        left
    })
}

fn namespace(args: &ApiArgs, api_type: &Type) -> LitStr {
    args.namespace.clone().unwrap_or_else(|| {
        let name = match api_type {
            Type::Path(path) => path
                .path
                .segments
                .last()
                .map(|segment| segment.ident.to_string()),
            _ => None,
        }
        .unwrap_or_default();
        let plugin = name.strip_suffix("Service").unwrap_or(&name);
        let mut id = String::new();
        for letter in plugin.chars() {
            if letter.is_ascii_uppercase() && !id.is_empty() {
                id.push('_');
            }
            id.push(letter.to_ascii_lowercase());
        }
        LitStr::new(&format!("plugin.{id}"), proc_macro2::Span::call_site())
    })
}

fn operation_id(namespace: &LitStr, route: &Route) -> TokenStream {
    let id = &route.id;
    quote!(concat!(#namespace, ".", #id))
}

pub(crate) fn path_params(item: DeriveInput) -> syn::Result<TokenStream> {
    let name = &item.ident;
    let Data::Struct(data) = &item.data else {
        return Err(syn::Error::new_spanned(
            name,
            "PathParams requires a struct",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            name,
            "PathParams requires named fields",
        ));
    };
    let rename_all = serde_name(&item.attrs, "rename_all")?;
    let mut names = Vec::new();
    let struct_default = serde_has_default(&item.attrs)?;
    for field in &fields.named {
        let Some(ident) = &field.ident else { continue };
        if !matches!(&field.ty, Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == "String"))
            || struct_default
            || serde_has_default(&field.attrs)?
        {
            continue;
        }
        let field_name = serde_name(&field.attrs, "rename")?
            .unwrap_or_else(|| rename_field(&ident.to_string(), rename_all.as_deref()));
        names.push(LitStr::new(&field_name, ident.span()));
    }
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics #name #ty_generics #where_clause {
            #[doc(hidden)]
            pub const fn has_path_field(name: &str) -> bool {
                const fn equal(left: &[u8], right: &[u8]) -> bool {
                    if left.len() != right.len() { return false; }
                    let mut index = 0;
                    while index < left.len() {
                        if left[index] != right[index] { return false; }
                        index += 1;
                    }
                    true
                }
                #(if equal(name.as_bytes(), #names.as_bytes()) { return true; })*
                false
            }
        }
    })
}

fn serde_name(attributes: &[syn::Attribute], name: &str) -> syn::Result<Option<String>> {
    let mut result = None;
    for attribute in attributes
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
    {
        let args = attribute.parse_args_with(
            syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
        )?;
        for arg in args {
            if !arg.path().is_ident(name) {
                continue;
            }
            match arg {
                syn::Meta::NameValue(value) => result = string_value(value),
                syn::Meta::List(list) => {
                    let cases = list.parse_args_with(
                        syn::punctuated::Punctuated::<syn::MetaNameValue, syn::Token![,]>::parse_terminated,
                    )?;
                    result = cases
                        .into_iter()
                        .find(|value| value.path.is_ident("deserialize"))
                        .and_then(string_value);
                }
                syn::Meta::Path(_) => {}
            }
        }
    }
    Ok(result)
}

fn string_value(value: syn::MetaNameValue) -> Option<String> {
    match value.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        }) => Some(lit.value()),
        _ => None,
    }
}

fn serde_has_default(attributes: &[syn::Attribute]) -> syn::Result<bool> {
    for attribute in attributes
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
    {
        let args = attribute.parse_args_with(
            syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
        )?;
        if args.iter().any(|arg| {
            ["default", "skip", "skip_deserializing", "flatten"]
                .iter()
                .any(|name| arg.path().is_ident(name))
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn rename_field(name: &str, rule: Option<&str>) -> String {
    let name = name.trim_start_matches("r#");
    match rule {
        Some("camelCase" | "PascalCase") => {
            let mut result = String::new();
            for segment in name.split('_').filter(|segment| !segment.is_empty()) {
                let mut chars = segment.chars();
                if let Some(first) = chars.next() {
                    let initial = if rule == Some("camelCase") && result.is_empty() {
                        first.to_ascii_lowercase()
                    } else {
                        first.to_ascii_uppercase()
                    };
                    result.push(initial);
                }
                result.push_str(chars.as_str());
            }
            result
        }
        Some("UPPERCASE" | "SCREAMING_SNAKE_CASE") => name.to_ascii_uppercase(),
        Some("kebab-case") => name.replace('_', "-"),
        Some("SCREAMING-KEBAB-CASE") => name.to_ascii_uppercase().replace('_', "-"),
        _ => name.to_owned(),
    }
}
