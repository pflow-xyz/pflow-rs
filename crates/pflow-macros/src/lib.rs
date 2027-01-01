//! Proc macros for pflow token model DSL.
//!
//! Provides `schema!` which parses and validates the S-expression DSL at
//! compile time, emitting efficient Schema construction code with zero
//! runtime parsing overhead.

use pflow_dsl::ast::*;
use proc_macro::TokenStream;
use quote::quote;

/// Parse a token model DSL string at compile time and emit a `Schema`.
///
/// # Example
///
/// ```ignore
/// use pflow::schema;
///
/// let s = schema!(r#"
///   (schema counter
///     (version v1.0.0)
///     (states
///       (state count :kind token :initial 5)
///     )
///     (actions
///       (action inc)
///     )
///     (arcs
///       (arc inc -> count)
///     )
///   )
/// "#);
/// assert_eq!(s.name, "counter");
/// ```
///
/// The code names `pflow_tokenmodel`, so the calling crate depends on it.
/// `pflow::schema!` has no such need.
#[proc_macro]
pub fn schema(input: TokenStream) -> TokenStream {
    let lit = syn::parse_macro_input!(input as syn::LitStr);
    expand(&lit, &quote!(pflow_tokenmodel))
}

/// `schema!` with the path to `pflow_tokenmodel` given: `path; "(schema ...)"`.
/// `pflow::schema!` passes its own re-export, so a crate that depends on
/// `pflow` alone can use it.
#[doc(hidden)]
#[proc_macro]
pub fn schema_at(input: TokenStream) -> TokenStream {
    let At { root, lit } = syn::parse_macro_input!(input as At);
    expand(&lit, &quote!(#root))
}

struct At {
    root: syn::Path,
    lit: syn::LitStr,
}

impl syn::parse::Parse for At {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let root = input.parse()?;
        input.parse::<syn::Token![;]>()?;
        Ok(At { root, lit: input.parse()? })
    }
}

/// `root` is the path the emitted code finds `pflow_tokenmodel` at.
fn expand(lit: &syn::LitStr, root: &proc_macro2::TokenStream) -> TokenStream {
    let dsl_text = lit.value();

    // Parse at compile time
    let node = match pflow_dsl::parse(&dsl_text) {
        Ok(n) => n,
        Err(e) => {
            return syn::Error::new(lit.span(), format!("DSL parse error: {e}"))
                .to_compile_error()
                .into()
        }
    };

    // Validate at compile time (interpret builds a Schema and calls validate())
    if let Err(e) = pflow_dsl::interpret::interpret(&node) {
        return syn::Error::new(lit.span(), format!("DSL validation error: {e}"))
            .to_compile_error()
            .into();
    }

    // Emit Schema construction code
    let tokens = emit_schema(&node, root);
    tokens.into()
}

fn emit_schema(node: &SchemaNode, root: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let name = &node.name;
    let version = &node.version;

    let states = node.states.iter().map(|s| emit_state(s, root));
    let actions = node.actions.iter().map(|a| emit_action(a, root));
    let arcs = node.arcs.iter().map(|a| emit_arc(a, root));
    let constraints = node.constraints.iter().map(|c| emit_constraint(c, root));

    let version_stmt = if version.is_empty() {
        quote! {}
    } else {
        quote! { schema.version = #version.into(); }
    };

    quote! {{
        let mut schema = #root::schema::Schema::new(#name);
        #version_stmt
        #( schema.add_state(#states); )*
        #( schema.add_action(#actions); )*
        #( schema.add_arc(#arcs); )*
        #( schema.add_constraint(#constraints); )*
        schema
    }}
}

fn emit_state(s: &StateNode, root: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let id = &s.id;
    let exported = s.exported;

    let kind = if s.kind == "token" {
        quote! { #root::schema::Kind::Token }
    } else {
        quote! { #root::schema::Kind::Data }
    };

    let typ = if s.typ.is_empty() {
        quote! { String::new() }
    } else {
        let t = &s.typ;
        quote! { #t.into() }
    };

    let initial = match &s.initial {
        Some(InitialValue::Int(n)) => {
            quote! { Some((#n as i64).into()) }
        }
        Some(InitialValue::Str(v)) => {
            quote! { Some(#v.into()) }
        }
        Some(InitialValue::Nil) | None => {
            quote! { None }
        }
    };

    quote! {
        #root::schema::State {
            id: #id.into(),
            kind: #kind,
            typ: #typ,
            initial: #initial,
            exported: #exported,
            ..Default::default()
        }
    }
}

fn emit_action(a: &ActionNode, root: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let id = &a.id;
    let guard = if a.guard.is_empty() {
        quote! { String::new() }
    } else {
        let g = &a.guard;
        quote! { #g.into() }
    };

    quote! {
        #root::schema::Action {
            id: #id.into(),
            guard: #guard,
            event_id: String::new(),
            event_bindings: None,
            ..Default::default()
        }
    }
}

fn emit_arc(a: &ArcNode, root: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let source = &a.source;
    let target = &a.target;

    let keys = if a.keys.is_empty() {
        quote! { vec![] }
    } else {
        let k = &a.keys;
        quote! { vec![#( #k.into() ),*] }
    };

    let value = if a.value.is_empty() {
        quote! { String::new() }
    } else {
        let v = &a.value;
        quote! { #v.into() }
    };

    quote! {
        #root::schema::Arc {
            source: #source.into(),
            target: #target.into(),
            keys: #keys,
            value: #value,
            ..Default::default()
        }
    }
}

fn emit_constraint(c: &ConstraintNode, root: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let id = &c.id;
    let expr = &c.expr;

    quote! {
        #root::schema::Constraint {
            id: #id.into(),
            expr: #expr.into(),
        }
    }
}

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
