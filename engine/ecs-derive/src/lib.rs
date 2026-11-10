//! `#[derive(Component, Reflect)]` for engine-ecs (`docs/design/ecs.md`, "Reflection, schema and
//! serialization"; `DECISIONS.md`, "ECS derive, step 2").
//!
//! On the type, `#[component(version = 2, id = "game::Health", migrate(from = 1, with = path), storage = "sparse", track = "entity", instance = "inherit",
//! enableable, opaque, on_add = path, on_insert = path, on_replace = path, on_remove = path)]`. On a
//! field, `#[schema(range = 0..=1000, unit = "hp", step = 1, slider, color = "linear",
//! angle = "degrees", hidden, read_only, multiline)]`, and `#[reflect(skip)]` to leave it out.
//! Doc comments become the schema's docs. The generated code names `::engine_ecs`.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::parse::ParseStream;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, ExprLit, Fields, Index, Lit, LitStr, Member, Meta,
    Path, Token, Type, parse_macro_input,
};

/// `impl Component`, from `#[component(...)]`.
#[proc_macro_derive(Component, attributes(component))]
pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    component(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// `impl Reflect`, from the type's fields, docs and `#[schema(...)]` hints.
#[proc_macro_derive(Reflect, attributes(component, schema, reflect))]
pub fn derive_reflect(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    reflect(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// What `#[component(...)]` says.
#[derive(Default)]
struct ComponentAttrs {
    version: Option<u32>,
    /// A fixed path for the stable type id, so moving the code keeps it.
    id: Option<LitStr>,
    /// Migration steps: the version each starts from, and its function.
    migrations: Vec<(u32, Path)>,
    storage: Option<String>,
    track: Option<String>,
    instance: Option<String>,
    enableable: bool,
    opaque: bool,
    on_add: Option<Path>,
    on_insert: Option<Path>,
    on_replace: Option<Path>,
    on_remove: Option<Path>,
}

/// A string option that must be one of `allowed`.
fn choice(meta: &syn::meta::ParseNestedMeta<'_>, allowed: &[&str]) -> syn::Result<String> {
    let value: LitStr = meta.value()?.parse()?;
    let text = value.value();
    if allowed.contains(&text.as_str()) {
        Ok(text)
    } else {
        Err(Error::new(
            value.span(),
            format!("expected one of {}", allowed.join(", ")),
        ))
    }
}

fn component_attrs(attrs: &[Attribute]) -> syn::Result<ComponentAttrs> {
    let mut out = ComponentAttrs::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("component")) {
        attr.parse_nested_meta(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();
            match key.as_str() {
                "version" => {
                    let lit: syn::LitInt = meta.value()?.parse()?;
                    out.version = Some(lit.base10_parse()?);
                }
                "id" => out.id = Some(meta.value()?.parse()?),
                "migrate" => {
                    let mut from = None;
                    let mut with = None;
                    meta.parse_nested_meta(|step| {
                        if step.path.is_ident("from") {
                            let lit: syn::LitInt = step.value()?.parse()?;
                            from = Some(lit.base10_parse::<u32>()?);
                        } else if step.path.is_ident("with") {
                            with = Some(step.value()?.parse::<Path>()?);
                        } else {
                            return Err(step.error("expected `from = N` or `with = path`"));
                        }
                        Ok(())
                    })?;
                    match (from, with) {
                        (Some(from), Some(with)) => out.migrations.push((from, with)),
                        _ => return Err(meta.error("`migrate` needs `from = N` and `with = path`")),
                    }
                }
                "storage" => {
                    let value: LitStr = meta.value()?.parse()?;
                    match value.value().as_str() {
                        "chunked" | "sparse" => out.storage = Some(value.value()),
                        "auto" => {
                            return Err(Error::new(
                                value.span(),
                                "`storage = \"auto\"` waits for adaptive storage; use \"chunked\" or \"sparse\"",
                            ));
                        }
                        _ => {
                            return Err(Error::new(
                                value.span(),
                                "expected one of chunked, sparse",
                            ));
                        }
                    }
                }
                "track" => out.track = Some(choice(&meta, &["chunk", "entity"])?),
                "instance" => out.instance = Some(choice(&meta, &["copy", "inherit", "skip"])?),
                "enableable" => out.enableable = true,
                "opaque" => out.opaque = true,
                "on_add" => out.on_add = Some(meta.value()?.parse()?),
                "on_insert" => out.on_insert = Some(meta.value()?.parse()?),
                "on_replace" => out.on_replace = Some(meta.value()?.parse()?),
                "on_remove" => out.on_remove = Some(meta.value()?.parse()?),
                _ => return Err(meta.error("unknown `component` key")),
            }
            Ok(())
        })?;
    }
    Ok(out)
}

fn component(input: &DeriveInput) -> syn::Result<Tokens> {
    let attrs = component_attrs(&input.attrs)?;
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let storage = match attrs.storage.as_deref() {
        Some("sparse") => quote!(::engine_ecs::component::Storage::Sparse),
        _ => quote!(::engine_ecs::component::Storage::Chunked),
    };
    let track = match attrs.track.as_deref() {
        Some("entity") => quote!(::engine_ecs::component::Track::Entity),
        _ => quote!(::engine_ecs::component::Track::Chunk),
    };
    let instance = attrs.instance.as_deref().unwrap_or("copy");
    let instance_tokens = match instance {
        "inherit" => quote!(::engine_ecs::component::Instance::Inherit),
        "skip" => quote!(::engine_ecs::component::Instance::Skip),
        _ => quote!(::engine_ecs::component::Instance::Copy),
    };
    let hook = |path: &Option<Path>| match path {
        Some(path) => quote!(::core::option::Option::Some(#path)),
        None => quote!(::core::option::Option::None),
    };
    let (on_add, on_insert, on_replace, on_remove) = (
        hook(&attrs.on_add),
        hook(&attrs.on_insert),
        hook(&attrs.on_replace),
        hook(&attrs.on_remove),
    );
    let enableable = attrs.enableable;
    let opaque = attrs.opaque;
    let reflect = if attrs.opaque {
        quote!(::core::option::Option::None)
    } else {
        quote!(::core::option::Option::Some(
            ::engine_ecs::reflect::Reflection::of::<Self>()
        ))
    };
    let copy = if instance == "copy" {
        quote! {
            fn instance_copy(&self) -> Self {
                ::core::clone::Clone::clone(self)
            }
        }
    } else {
        Tokens::new()
    };
    Ok(quote! {
        impl #impl_generics ::engine_ecs::component::Component for #name #ty_generics #where_clause {
            const ENABLEABLE: bool = #enableable;
            const STORAGE: ::engine_ecs::component::Storage = #storage;
            const TRACK: ::engine_ecs::component::Track = #track;
            const HOOKS: ::engine_ecs::component::Hooks = ::engine_ecs::component::Hooks {
                on_add: #on_add,
                on_insert: #on_insert,
                on_replace: #on_replace,
                on_remove: #on_remove,
            };
            const INSTANCE: ::engine_ecs::component::Instance = #instance_tokens;
            const REFLECT: ::core::option::Option<::engine_ecs::reflect::Reflection> = #reflect;
            const OPAQUE_ON_PURPOSE: bool = #opaque;
            #copy
        }
    })
}

/// A type's or field's doc comment: each line with its first space trimmed, joined by newlines.
fn docs(attrs: &[Attribute]) -> String {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            Meta::NameValue(nv) => match &nv.value {
                Expr::Lit(ExprLit {
                    lit: Lit::Str(s), ..
                }) => Some(s.value()),
                _ => None,
            },
            _ => None,
        })
        .map(|line| line.strip_prefix(' ').unwrap_or(&line).to_owned())
        .collect();
    lines.join("\n").trim().to_owned()
}

/// A number in an attribute, with an optional minus sign.
fn number(input: ParseStream<'_>) -> syn::Result<f64> {
    let negative = input.peek(Token![-]);
    if negative {
        input.parse::<Token![-]>()?;
    }
    let value = match input.parse::<Lit>()? {
        Lit::Int(i) => i.base10_parse::<f64>()?,
        Lit::Float(f) => f.base10_parse::<f64>()?,
        other => return Err(Error::new(other.span(), "expected a number")),
    };
    Ok(if negative { -value } else { value })
}

/// What `#[schema(...)]` says about a field, as `Hints` tokens.
fn hints(attrs: &[Attribute]) -> syn::Result<Tokens> {
    let mut parts: Vec<Tokens> = Vec::new();
    for attr in attrs.iter().filter(|a| a.path().is_ident("schema")) {
        attr.parse_nested_meta(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();
            match key.as_str() {
                "unit" => {
                    let unit: LitStr = meta.value()?.parse()?;
                    parts.push(quote!(unit: ::core::option::Option::Some(#unit)));
                }
                "range" => {
                    let input = meta.value()?;
                    let low = number(input)?;
                    input.parse::<Token![..=]>()?;
                    let high = number(input)?;
                    parts.push(quote!(range: ::core::option::Option::Some((#low, #high))));
                }
                "step" => {
                    let step = number(meta.value()?)?;
                    parts.push(quote!(step: ::core::option::Option::Some(#step)));
                }
                "slider" => parts.push(quote!(slider: true)),
                "hidden" => parts.push(quote!(hidden: true)),
                "read_only" => parts.push(quote!(read_only: true)),
                "multiline" => parts.push(quote!(multiline: true)),
                "color" => {
                    let space = match choice(&meta, &["srgb", "linear"])?.as_str() {
                        "srgb" => quote!(Srgb),
                        _ => quote!(Linear),
                    };
                    parts.push(quote!(color: ::core::option::Option::Some(
                        ::engine_ecs::reflect::ColorSpace::#space
                    )));
                }
                "angle" => {
                    let unit = match choice(&meta, &["degrees", "radians"])?.as_str() {
                        "degrees" => quote!(Degrees),
                        _ => quote!(Radians),
                    };
                    parts.push(quote!(angle: ::core::option::Option::Some(
                        ::engine_ecs::reflect::AngleUnit::#unit
                    )));
                }
                _ => return Err(meta.error("unknown `schema` key")),
            }
            Ok(())
        })?;
    }
    Ok(quote!(::engine_ecs::reflect::Hints { #(#parts,)* ..::engine_ecs::reflect::Hints::NONE }))
}

/// Whether `#[reflect(skip)]` is on a field.
fn skipped(attrs: &[Attribute]) -> syn::Result<bool> {
    let mut skip = false;
    for attr in attrs.iter().filter(|a| a.path().is_ident("reflect")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip") {
                skip = true;
                Ok(())
            } else {
                Err(meta.error("unknown `reflect` key; the only one is `skip`"))
            }
        })?;
    }
    Ok(skip)
}

/// One field of a struct or variant: how it's reached, its name in values, and its type.
struct FieldInfo {
    member: Member,
    /// A binding for it in a pattern.
    binding: syn::Ident,
    name: String,
    ty: Type,
    docs: String,
    hints: Tokens,
    skip: bool,
}

fn field_infos(fields: &Fields) -> syn::Result<Vec<FieldInfo>> {
    fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let (member, name) = match &f.ident {
                Some(ident) => (Member::Named(ident.clone()), ident.to_string()),
                None => (Member::Unnamed(Index::from(i)), i.to_string()),
            };
            Ok(FieldInfo {
                member,
                binding: format_ident!("field_{}", i),
                name,
                ty: f.ty.clone(),
                docs: docs(&f.attrs),
                hints: hints(&f.attrs)?,
                skip: skipped(&f.attrs)?,
            })
        })
        .collect()
}

/// `Field` descriptions for the fields that aren't skipped.
fn field_schemas(fields: &[FieldInfo]) -> Vec<Tokens> {
    fields
        .iter()
        .filter(|f| !f.skip)
        .map(|f| {
            let (name, docs, ty, hints) = (&f.name, &f.docs, &f.ty, &f.hints);
            quote! {
                ::engine_ecs::reflect::Field {
                    name: #name,
                    docs: #docs,
                    shape: <#ty as ::engine_ecs::reflect::Reflect>::schema().shape,
                    hints: #hints,
                }
            }
        })
        .collect()
}

/// A struct value from the fields, each read through `access` (`&self.x`, or a binding).
fn struct_value(fields: &[FieldInfo], access: impl Fn(&FieldInfo) -> Tokens) -> Tokens {
    let entries = fields.iter().filter(|f| !f.skip).map(|f| {
        let name = &f.name;
        let read = access(f);
        quote!((::std::string::String::from(#name), ::engine_ecs::reflect::Reflect::to_value(#read)))
    });
    quote!(::engine_ecs::reflect::Value::Struct(
        ::std::vec![#(#entries),*]
    ))
}

/// Each field read from a struct value, or its default if skipped, as `member: expr` pairs.
fn read_named(fields: &[FieldInfo], source: &Tokens) -> Vec<Tokens> {
    fields
        .iter()
        .map(|f| {
            let member = &f.member;
            if f.skip {
                quote!(#member: ::core::default::Default::default())
            } else {
                let (name, ty) = (&f.name, &f.ty);
                quote!(#member: #source.field::<#ty>(#name)?)
            }
        })
        .collect()
}

fn reflect(input: &DeriveInput) -> syn::Result<Tokens> {
    let attrs = component_attrs(&input.attrs)?;
    let version = attrs.version.unwrap_or(1);
    let name = &input.ident;
    let name_text = name.to_string();
    // The stable type id hashes this (`DECISIONS.md`, "ECS stable ids, step 3").
    let path = match &attrs.id {
        Some(id) => quote!(#id),
        None => quote!(::core::concat!(::core::module_path!(), "::", #name_text)),
    };
    let type_docs = docs(&input.attrs);
    let mut generics = input.generics.clone();
    for param in generics.type_params_mut() {
        param
            .bounds
            .push(syn::parse_quote!(::engine_ecs::reflect::Reflect));
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let body = match &input.data {
        Data::Struct(data) => reflect_struct(&name_text, &data.fields)?,
        Data::Enum(data) => reflect_enum(&name_text, data)?,
        Data::Union(_) => {
            return Err(Error::new_spanned(name, "a union can't be reflected"));
        }
    };
    let ReflectBody {
        shape,
        to_value,
        from_value,
        field_any,
        field_any_mut,
    } = body;
    // Each skipped field, as `field` or, in an enum, `Variant.field`, for the lint.
    let mut skipped_names: Vec<String> = Vec::new();
    match &input.data {
        Data::Struct(data) => {
            for f in field_infos(&data.fields)? {
                if f.skip {
                    skipped_names.push(f.name);
                }
            }
        }
        Data::Enum(data) => {
            for variant in &data.variants {
                for f in field_infos(&variant.fields)? {
                    if f.skip {
                        skipped_names.push(format!("{}.{}", variant.ident, f.name));
                    }
                }
            }
        }
        Data::Union(_) => {}
    }
    let skipped_fields = if skipped_names.is_empty() {
        Tokens::new()
    } else {
        quote! {
            fn skipped_fields() -> ::std::vec::Vec<&'static str> {
                ::std::vec![#(#skipped_names),*]
            }
        }
    };
    // `#[reflect(default)]` on the type: its `Default` fills fields a save lacks.
    let mut declared_default = false;
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("reflect")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("default") {
                declared_default = true;
                Ok(())
            } else {
                Err(meta.error("unknown `reflect` key on a type; the only one is `default`"))
            }
        })?;
    }
    let default_value = if declared_default {
        quote! {
            fn default_value() -> ::core::option::Option<::engine_ecs::reflect::Value> {
                ::core::option::Option::Some(::engine_ecs::reflect::Reflect::to_value(
                    &<Self as ::core::default::Default>::default(),
                ))
            }
        }
    } else {
        Tokens::new()
    };
    let migrations = if attrs.migrations.is_empty() {
        Tokens::new()
    } else {
        let steps = attrs.migrations.iter().map(
            |(from, with)| quote!(::engine_ecs::reflect::Migration { from: #from, run: #with }),
        );
        quote! {
            fn migrations() -> ::std::vec::Vec<::engine_ecs::reflect::Migration> {
                ::std::vec![#(#steps),*]
            }
        }
    };
    Ok(quote! {
        impl #impl_generics ::engine_ecs::reflect::Reflect for #name #ty_generics #where_clause {
            fn schema() -> ::engine_ecs::reflect::Schema {
                ::engine_ecs::reflect::Schema {
                    name: #name_text,
                    path: #path,
                    docs: #type_docs,
                    version: #version,
                    shape: #shape,
                }
            }
            fn to_value(&self) -> ::engine_ecs::reflect::Value {
                #to_value
            }
            fn from_value(
                value: &::engine_ecs::reflect::Value,
            ) -> ::core::result::Result<Self, ::engine_ecs::reflect::ReflectError> {
                #from_value
            }
            #migrations
            #default_value
            #skipped_fields
            #field_any
            #field_any_mut
        }
    })
}

/// The generated parts of an `impl Reflect`.
struct ReflectBody {
    shape: Tokens,
    to_value: Tokens,
    from_value: Tokens,
    field_any: Tokens,
    field_any_mut: Tokens,
}

fn reflect_struct(name: &str, fields: &Fields) -> syn::Result<ReflectBody> {
    let infos = field_infos(fields)?;
    let schemas = field_schemas(&infos);
    let shape = quote! {
        ::engine_ecs::reflect::Shape::Struct { name: #name, fields: ::std::vec![#(#schemas),*] }
    };
    let to_value = struct_value(&infos, |f| {
        let member = &f.member;
        quote!(&self.#member)
    });
    let reads = read_named(&infos, &quote!(value));
    let from_value = quote! {
        if !::core::matches!(value, ::engine_ecs::reflect::Value::Struct(_)) {
            return ::core::result::Result::Err(::engine_ecs::reflect::ReflectError::Mismatch {
                path: ::std::string::String::new(),
                expected: "a struct",
                found: value.kind(),
            });
        }
        ::core::result::Result::Ok(Self { #(#reads),* })
    };
    let reached: Vec<&FieldInfo> = infos.iter().filter(|f| !f.skip).collect();
    let names: Vec<&String> = reached.iter().map(|f| &f.name).collect();
    let members: Vec<&Member> = reached.iter().map(|f| &f.member).collect();
    let field_any = quote! {
        fn field_any(&self, name: &str) -> ::core::option::Option<&dyn ::core::any::Any> {
            match name {
                #(#names => ::core::option::Option::Some(&self.#members),)*
                _ => ::core::option::Option::None,
            }
        }
    };
    let field_any_mut = quote! {
        fn field_any_mut(&mut self, name: &str) -> ::core::option::Option<&mut dyn ::core::any::Any> {
            match name {
                #(#names => ::core::option::Option::Some(&mut self.#members),)*
                _ => ::core::option::Option::None,
            }
        }
    };
    Ok(ReflectBody {
        shape,
        to_value,
        from_value,
        field_any,
        field_any_mut,
    })
}

fn reflect_enum(name: &str, data: &syn::DataEnum) -> syn::Result<ReflectBody> {
    let mut variant_schemas = Vec::new();
    let mut to_arms = Vec::new();
    let mut from_arms = Vec::new();
    for variant in &data.variants {
        let ident = &variant.ident;
        let text = ident.to_string();
        let variant_docs = docs(&variant.attrs);
        let infos = field_infos(&variant.fields)?;
        // A skipped field is matched as `_`, since it isn't written.
        let bindings: Vec<Tokens> = infos
            .iter()
            .map(|f| {
                if f.skip {
                    quote!(_)
                } else {
                    let binding = &f.binding;
                    quote!(#binding)
                }
            })
            .collect();
        match &variant.fields {
            Fields::Unit => {
                variant_schemas.push(quote! {
                    ::engine_ecs::reflect::Variant {
                        name: #text,
                        docs: #variant_docs,
                        fields: ::engine_ecs::reflect::VariantFields::Unit,
                    }
                });
                to_arms.push(quote! {
                    Self::#ident => ::engine_ecs::reflect::Value::Enum {
                        variant: ::std::string::String::from(#text),
                        value: ::core::option::Option::None,
                    }
                });
                from_arms.push(quote!(#text => ::core::result::Result::Ok(Self::#ident)));
            }
            Fields::Unnamed(_) => {
                let shapes = infos.iter().filter(|f| !f.skip).map(|f| {
                    let ty = &f.ty;
                    quote!(<#ty as ::engine_ecs::reflect::Reflect>::schema().shape)
                });
                variant_schemas.push(quote! {
                    ::engine_ecs::reflect::Variant {
                        name: #text,
                        docs: #variant_docs,
                        fields: ::engine_ecs::reflect::VariantFields::Tuple(::std::vec![#(#shapes),*]),
                    }
                });
                let kept = infos
                    .iter()
                    .filter(|f| !f.skip)
                    .map(|f| &f.binding)
                    .map(|b| quote!(::engine_ecs::reflect::Reflect::to_value(#b)));
                to_arms.push(quote! {
                    Self::#ident(#(#bindings),*) => ::engine_ecs::reflect::Value::Enum {
                        variant: ::std::string::String::from(#text),
                        value: ::core::option::Option::Some(::std::boxed::Box::new(
                            ::engine_ecs::reflect::Value::List(::std::vec![#(#kept),*])
                        )),
                    }
                });
                let mut index = 0usize;
                let reads = infos.iter().map(|f| {
                    if f.skip {
                        quote!(::core::default::Default::default())
                    } else {
                        let ty = &f.ty;
                        let at = index;
                        index += 1;
                        quote!(inner.element::<#ty>(#at)?)
                    }
                });
                let reads: Vec<Tokens> = reads.collect();
                from_arms
                    .push(quote!(#text => ::core::result::Result::Ok(Self::#ident(#(#reads),*))));
            }
            Fields::Named(_) => {
                let schemas = field_schemas(&infos);
                variant_schemas.push(quote! {
                    ::engine_ecs::reflect::Variant {
                        name: #text,
                        docs: #variant_docs,
                        fields: ::engine_ecs::reflect::VariantFields::Struct(::std::vec![#(#schemas),*]),
                    }
                });
                let members: Vec<&Member> = infos.iter().map(|f| &f.member).collect();
                let value = struct_value(&infos, |f| {
                    let binding = &f.binding;
                    quote!(#binding)
                });
                to_arms.push(quote! {
                    Self::#ident { #(#members: #bindings),* } => ::engine_ecs::reflect::Value::Enum {
                        variant: ::std::string::String::from(#text),
                        value: ::core::option::Option::Some(::std::boxed::Box::new(#value)),
                    }
                });
                let reads = read_named(&infos, &quote!(inner));
                from_arms.push(
                    quote!(#text => ::core::result::Result::Ok(Self::#ident { #(#reads),* })),
                );
            }
        }
    }
    let shape = quote! {
        ::engine_ecs::reflect::Shape::Enum { name: #name, variants: ::std::vec![#(#variant_schemas),*] }
    };
    let to_value = quote! {
        match self {
            #(#to_arms,)*
        }
    };
    let from_value = quote! {
        let (variant, inner) = value.variant()?;
        let _ = inner;
        match variant {
            #(#from_arms,)*
            other => ::core::result::Result::Err(::engine_ecs::reflect::ReflectError::UnknownVariant {
                path: ::std::string::String::new(),
                name: ::std::string::String::from(other),
            }),
        }
    };
    Ok(ReflectBody {
        shape,
        to_value,
        from_value,
        field_any: Tokens::new(),
        field_any_mut: Tokens::new(),
    })
}
