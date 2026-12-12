use crate::{return_type, route_methods};
use std::collections::BTreeSet;
use syn::parse::{Parse, ParseStream};
use syn::{
    ExprArray, FnArg, GenericArgument, Ident, ImplItemFn, ItemImpl, LitInt, LitStr, Meta, Path,
    PathArguments, Token, Type,
};

#[derive(Default)]
pub(crate) struct ApiArgs {
    pub namespace: Option<LitStr>,
    pub errors: Option<Path>,
    /// `fn(KitRefusal) -> PluginError`: the plugin's declared error for each refusal the kit raises.
    pub kit: Option<Path>,
}

impl Parse for ApiArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let name: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match name.to_string().as_str() {
                "namespace" if args.namespace.is_none() => args.namespace = Some(input.parse()?),
                "errors" if args.errors.is_none() => args.errors = Some(input.parse()?),
                "kit" if args.kit.is_none() => args.kit = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new(
                        name.span(),
                        "unknown or repeated api option",
                    ));
                }
            }
            comma(input)?;
        }
        Ok(args)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    System,
}

impl Method {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "get" => Self::Get,
            "head" => Self::Head,
            "post" => Self::Post,
            "put" => Self::Put,
            "patch" => Self::Patch,
            "delete" => Self::Delete,
            "system" => Self::System,
            _ => return None,
        })
    }

    pub fn ident(self) -> Ident {
        quote::format_ident!(
            "{}",
            match self {
                Self::Get => "Get",
                Self::Head => "Head",
                Self::Post => "Post",
                Self::Put => "Put",
                Self::Patch => "Patch",
                Self::Delete => "Delete",
                Self::System => "System",
            }
        )
    }

    pub fn is_query(self) -> bool {
        matches!(self, Self::Get | Self::Head)
    }
}

struct Options {
    path: LitStr,
    id: Option<LitStr>,
    staff: bool,
    max_body: Option<LitInt>,
    current_view: bool,
    repository_ledger: bool,
    permissions: ExprArray,
    host: ExprArray,
}

impl Parse for Options {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut options = Self {
            path: input.parse()?,
            id: None,
            staff: false,
            max_body: None,
            current_view: false,
            repository_ledger: false,
            permissions: syn::parse_quote!([]),
            host: syn::parse_quote!([]),
        };
        let mut seen = BTreeSet::new();
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let name: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            if !seen.insert(name.to_string()) {
                return Err(syn::Error::new(name.span(), "repeated route option"));
            }
            match name.to_string().as_str() {
                "id" => options.id = Some(input.parse()?),
                "audience" => {
                    let audience: Ident = input.parse()?;
                    if audience != "staff" && audience != "user" {
                        return Err(syn::Error::new(audience.span(), "expected user or staff"));
                    }
                    options.staff = audience == "staff";
                }
                "max_body" => {
                    let size: LitInt = input.parse()?;
                    if !(1..=1024 * 1024).contains(&size.base10_parse::<u32>()?) {
                        return Err(syn::Error::new(size.span(), "max_body must be 1..=1048576"));
                    }
                    options.max_body = Some(size);
                }
                "replay" => {
                    let strategy: Ident = input.parse()?;
                    if strategy != "current_view" {
                        return Err(syn::Error::new(strategy.span(), "expected current_view"));
                    }
                    options.current_view = true;
                }
                "ledger" => {
                    let ledger: Ident = input.parse()?;
                    if ledger != "repository" {
                        return Err(syn::Error::new(ledger.span(), "expected repository"));
                    }
                    options.repository_ledger = true;
                }
                "permissions" => options.permissions = input.parse()?,
                "host" => options.host = input.parse()?,
                _ => return Err(syn::Error::new(name.span(), "unknown route option")),
            }
        }
        Ok(options)
    }
}

fn comma(input: ParseStream) -> syn::Result<()> {
    if !input.is_empty() {
        input.parse::<Token![,]>()?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Extractor {
    User,
    Staff,
    System,
    Path,
    Query,
    Json,
}

#[derive(Clone)]
pub(crate) struct Argument {
    pub kind: Extractor,
    pub payload: Option<Type>,
}

pub(crate) struct Route {
    pub method: Method,
    pub path: LitStr,
    pub id: LitStr,
    pub params: Vec<LitStr>,
    pub staff: bool,
    pub current_view: bool,
    pub repository_ledger: bool,
    pub max_body: Option<LitInt>,
    pub permissions: ExprArray,
    pub host: ExprArray,
    pub function: Ident,
    pub receiver: bool,
    pub output: Type,
    pub arguments: Vec<Argument>,
}

impl Route {
    pub fn identity(&self) -> Extractor {
        match (self.method, self.staff) {
            (Method::System, _) => Extractor::System,
            (_, true) => Extractor::Staff,
            _ => Extractor::User,
        }
    }
}

pub(crate) fn routes(item: &mut ItemImpl) -> syn::Result<Vec<Route>> {
    if item.trait_.is_some() || !item.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.self_ty,
            "expected a concrete inherent impl",
        ));
    }
    let mut routes = Vec::new();
    for method in route_methods(item) {
        if let Some(route) = route(method)? {
            routes.push(route);
        }
    }
    if routes.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.self_ty,
            "expected at least one route",
        ));
    }
    for (index, a) in routes.iter().enumerate() {
        for b in &routes[..index] {
            if a.id.value() == b.id.value() || overlaps(a, b) {
                return Err(syn::Error::new(
                    a.path.span(),
                    "duplicate operation or overlapping HTTP route",
                ));
            }
        }
    }
    Ok(routes)
}

fn route(function: &mut ImplItemFn) -> syn::Result<Option<Route>> {
    let mut attributes = function
        .attrs
        .iter()
        .enumerate()
        .filter_map(|(index, attr)| {
            Method::from_name(&attr.path().get_ident()?.to_string()).map(|method| (index, method))
        });
    let Some((index, method)) = attributes.next() else {
        return Ok(None);
    };
    if attributes.next().is_some() {
        return Err(syn::Error::new_spanned(
            function,
            "a method may declare only one route",
        ));
    }
    let attribute = function.attrs.remove(index);
    if !matches!(attribute.meta, Meta::List(_))
        || function.sig.asyncness.is_none()
        || function.sig.unsafety.is_some()
        || !function.sig.generics.params.is_empty()
    {
        return Err(syn::Error::new_spanned(
            function,
            "a route must be a safe async function without generics",
        ));
    }
    let options: Options = attribute.parse_args()?;
    let output = return_type(function)?.clone();
    if method == Method::Head && !matches!(&output, Type::Tuple(tuple) if tuple.elems.is_empty()) {
        return Err(syn::Error::new_spanned(
            &output,
            "HEAD handlers must return Result<()>",
        ));
    }
    if (options.current_view || options.repository_ledger)
        && (method.is_query() || method == Method::System)
    {
        return Err(syn::Error::new(
            options.path.span(),
            "replay and ledger options require an HTTP command",
        ));
    }
    let function_name = function.sig.ident.clone();
    let name = function_name.to_string();
    let (id, params) = if method == Method::System {
        if options.id.is_some() || options.staff {
            return Err(syn::Error::new(
                options.path.span(),
                "system callbacks take their operation id as the first argument",
            ));
        }
        (options.path.clone(), Vec::new())
    } else {
        let fallback = if let Some(name) = name.strip_prefix("admin_").filter(|_| options.staff) {
            format!("admin.{name}")
        } else {
            name
        };
        (
            options
                .id
                .unwrap_or_else(|| LitStr::new(&fallback, function_name.span())),
            path_params(&options.path)?,
        )
    };
    let mut receiver = false;
    let mut arguments = Vec::new();
    for input in &function.sig.inputs {
        match input {
            FnArg::Receiver(arg)
                if arg.reference.is_some()
                    && arg.mutability.is_none()
                    && arg.colon_token.is_none() =>
            {
                receiver = true
            }
            FnArg::Receiver(arg) => return Err(syn::Error::new_spanned(arg, "expected &self")),
            FnArg::Typed(arg) => arguments.push(extractor(&arg.ty)?),
        }
    }
    let route = Route {
        method,
        output,
        receiver,
        arguments,
        function: function_name,
        path: options.path,
        id,
        params,
        staff: options.staff,
        max_body: options.max_body,
        current_view: options.current_view,
        repository_ledger: options.repository_ledger,
        permissions: options.permissions,
        host: options.host,
    };
    validate_extractors(&route)?;
    Ok(Some(route))
}

fn extractor(ty: &Type) -> syn::Result<Argument> {
    let fail = || {
        syn::Error::new_spanned(
            ty,
            "expected User, Staff, System, Path<T>, Query<T> or Json<T>",
        )
    };
    let Type::Path(path) = ty else {
        return Err(fail());
    };
    let segment = path.path.segments.last().ok_or_else(fail)?;
    let kind = match segment.ident.to_string().as_str() {
        "User" => Extractor::User,
        "Staff" => Extractor::Staff,
        "System" => Extractor::System,
        "Path" => Extractor::Path,
        "Query" => Extractor::Query,
        "Json" => Extractor::Json,
        _ => return Err(fail()),
    };
    let payload = match (&segment.arguments, kind) {
        (PathArguments::None, Extractor::User | Extractor::Staff | Extractor::System) => None,
        (
            PathArguments::AngleBracketed(args),
            Extractor::Path | Extractor::Query | Extractor::Json,
        ) if args.args.len() == 1 => {
            let Some(GenericArgument::Type(payload)) = args.args.first() else {
                return Err(fail());
            };
            Some(payload.clone())
        }
        _ => return Err(fail()),
    };
    Ok(Argument { kind, payload })
}

fn validate_extractors(route: &Route) -> syn::Result<()> {
    let count = |kind| {
        route
            .arguments
            .iter()
            .filter(|argument| argument.kind == kind)
            .count()
    };
    let callers = count(Extractor::User) + count(Extractor::Staff) + count(Extractor::System);
    if callers != 1 || count(route.identity()) != 1 {
        return Err(syn::Error::new(
            route.function.span(),
            "exactly one caller extractor matching the route audience is required",
        ));
    }
    if count(Extractor::Path) > 1
        || count(Extractor::Query) + count(Extractor::Json) > 1
        || (route.method.is_query() && count(Extractor::Json) != 0)
        || (!route.method.is_query() && count(Extractor::Query) != 0)
        || (route.params.is_empty() && count(Extractor::Path) != 0)
        || (!route.params.is_empty()
            && route
                .arguments
                .iter()
                .all(|argument| argument.payload.is_none()))
    {
        return Err(syn::Error::new(
            route.function.span(),
            "extractors do not match the HTTP method or route parameters",
        ));
    }
    Ok(())
}

fn path_params(path: &LitStr) -> syn::Result<Vec<LitStr>> {
    let raw = path.value();
    let invalid = || {
        syn::Error::new(
            path.span(),
            "expected lowercase literal segments and lowerCamelCase path parameters",
        )
    };
    let tail = raw
        .strip_prefix('/')
        .filter(|_| raw.len() <= 2048)
        .ok_or_else(invalid)?;
    let mut params = BTreeSet::new();
    if !tail.is_empty() {
        for segment in tail.split('/') {
            if let Some(parameter) = parameter(segment) {
                if !parameter
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_lowercase)
                    || !parameter.bytes().all(|byte| byte.is_ascii_alphanumeric())
                {
                    return Err(invalid());
                }
                if !params.insert(parameter) {
                    return Err(syn::Error::new(path.span(), "repeated path parameter"));
                }
            } else if !segment
                .as_bytes()
                .first()
                .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                || !segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            {
                return Err(invalid());
            }
        }
    }
    Ok(params
        .into_iter()
        .map(|name| LitStr::new(name, path.span()))
        .collect())
}

fn parameter(segment: &str) -> Option<&str> {
    segment.strip_prefix('{')?.strip_suffix('}')
}

fn overlaps(a: &Route, b: &Route) -> bool {
    if a.method != b.method || a.method == Method::System {
        return false;
    }
    let a = a.path.value();
    let b = b.path.value();
    let a = a.split('/');
    let b = b.split('/');
    a.clone().count() == b.clone().count()
        && a.zip(b)
            .all(|(a, b)| a == b || parameter(a).is_some() || parameter(b).is_some())
}
