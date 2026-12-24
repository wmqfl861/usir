// SPDX-License-Identifier: AGPL-3.0-only

//! `async fn` in the traits of the core library, which are used as
//! `dyn Trait`. The members of the workspace get it under the name
//! `async_trait`:
//!
//! ```
//! use std::sync::Arc;
//!
//! # use usir_async_trait::async_trait;
//! # struct Room; struct Error;
//! #[async_trait]
//! trait Gateway: Send + Sync {
//!     async fn join(&self, room: &Room) -> Result<(), Error>;
//! }
//!
//! struct Client;
//!
//! #[async_trait]
//! impl Gateway for Client {
//!     async fn join(&self, _room: &Room) -> Result<(), Error> {
//!         Ok(())
//!     }
//! }
//!
//! let gateway: Arc<dyn Gateway> = Arc::new(Client);
//! ```
//!
//! # Why not the crate async-trait
//!
//! For what the compiler makes of it. Both macros put the future into a box.
//! That crate gives every reference among the arguments a lifetime of its own
//! and says of each that it outlives the future:
//!
//! ```text
//! fn join<'life0, 'life1, 'async_trait>(&'life0 self, room: &'life1 Room)
//!     -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'async_trait>>
//! where 'life0: 'async_trait, 'life1: 'async_trait, Self: 'async_trait;
//! ```
//!
//! The box wants a future that is `Send`, and whether one is depends on every
//! type inside. With matrix-sdk's client among them these are thousands. The
//! compiler remembers what it has found out about a type, but not where such
//! conditions hold (`where 'life0: …`): there it looks at all of them again in
//! each method. usir-matrix took 112 s to compile, and nothing that uses it
//! could start earlier.
//!
//! Here all of them have the lifetime of the future, which needs no
//! condition, and usir-matrix takes 18 s (docs/adr/0030 has more numbers):
//!
//! ```text
//! fn join<'future>(&'future self, room: &'future Room)
//!     -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'future>>;
//! ```
//!
//! A caller does not notice: a reference to something that lives longer also
//! passes for one with the shorter lifetime.
//!
//! # What it does not do
//!
//! Traits of other crates, such as the stores of matrix-sdk, are written with
//! the crate async-trait, and an implementation has to match. The workspace
//! has that one as `async_trait_crate`.
//!
//! The methods have no parameters of their own, neither types nor lifetimes.
//! A trait with those could not be used as `dyn Trait` anyway, or would need
//! the conditions again:
//!
//! ```compile_fail
//! # use usir_async_trait::async_trait;
//! #[async_trait]
//! trait Store {
//!     async fn put<T: Send>(&self, value: T);
//! }
//! ```
//!
//! ```compile_fail
//! # use usir_async_trait::async_trait;
//! #[async_trait]
//! trait Store {
//!     async fn longest<'a>(&self, one: &'a str, other: &'a str) -> &'a str;
//! }
//! ```
//!
//! Every future is `Send`:
//!
//! ```compile_fail
//! # use usir_async_trait::async_trait;
//! #[async_trait(?Send)]
//! trait Store {
//!     async fn put(&self, value: u8);
//! }
//! ```
//!
//! ```compile_fail,E0277
//! # use usir_async_trait::async_trait;
//! #[async_trait]
//! trait Store {
//!     async fn put(&self, value: u8);
//! }
//!
//! struct Counter(std::cell::Cell<u8>);
//!
//! #[async_trait]
//! impl Store for Counter {
//!     async fn put(&self, value: u8) {
//!         self.0.set(value);
//!     }
//! }
//! ```

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::visit_mut::{self, VisitMut};
use syn::{
    Block, Error, FnArg, ImplItem, Item, Lifetime, ParenthesizedGenericArguments, Pat, ReceiverKind, ReturnType,
    Signature, TraitItem, Type, TypeFnPtr, TypeReference, parse_quote, parse_quote_spanned,
};

/// On a trait and on each implementation of it: every `async fn` becomes a
/// method that returns its future in a box. See the crate's description.
#[proc_macro_attribute]
pub fn async_trait(arguments: proc_macro::TokenStream, item: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand(arguments.into(), item.into())
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(arguments: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    if !arguments.is_empty() {
        return refuse(arguments, "takes no arguments; every future is `Send`");
    }
    let mut item = syn::parse2(item)?;
    match &mut item {
        Item::Trait(item) => {
            for member in &mut item.items {
                if let TraitItem::Fn(method) = member {
                    boxed(&mut method.sig, method.default.as_mut())?;
                }
            }
        }
        Item::Impl(item) => {
            for member in &mut item.items {
                if let ImplItem::Fn(method) = member {
                    boxed(&mut method.sig, Some(&mut method.block))?;
                }
            }
        }
        _ => return Err(Error::new(Span::call_site(), "goes on a trait or on an `impl` of one")),
    }
    Ok(item.into_token_stream())
}

/// Makes a method that returns a boxed future of an `async fn`. `block` is
/// its body, which a method of a trait may not have.
fn boxed(sig: &mut Signature, block: Option<&mut Block>) -> syn::Result<()> {
    if sig.asyncness.take().is_none() {
        return Ok(());
    }
    if let Some(parameter) = sig.generics.params.first() {
        return refuse(parameter, "an `async fn` of such a trait has no parameters of its own");
    }

    // The future keeps all arguments until it is done, like that of any
    // `async fn`, also those that the body does not use.
    let mut kept = Vec::new();
    for (position, argument) in sig.inputs.iter_mut().enumerate() {
        OfTheFuture.visit_fn_arg_mut(argument);
        let argument = match argument {
            FnArg::Typed(argument) => argument,
            FnArg::Receiver(receiver) if matches!(receiver.kind, ReceiverKind::Reference(..)) => continue,
            FnArg::Receiver(receiver) => {
                return refuse(receiver, "an `async fn` of such a trait takes `&self` or `&mut self`");
            }
        };
        if block.is_some() && matches!(*argument.pat, Pat::Wild(_)) {
            let name = format_ident!("_argument{position}", span = Span::mixed_site());
            *argument.pat = parse_quote!(#name);
        }
        match &mut *argument.pat {
            Pat::Wild(_) => {}
            Pat::Ident(name) if name.by_ref.is_none() && name.subpat.is_none() => {
                let given = &name.ident;
                kept.push(quote!(let #name = #given;));
                name.mutability = None;
            }
            other => return refuse(other, "give the argument a name and take it apart in the body"),
        }
    }
    let output: Type = match &mut sig.output {
        ReturnType::Default => parse_quote!(()),
        ReturnType::Type(_, output) => {
            OfTheFuture.visit_type_mut(output);
            (**output).clone()
        }
    };
    let future = lifetime();
    sig.generics.params.push(parse_quote!(#future));
    sig.output = parse_quote! {
        -> ::core::pin::Pin<::std::boxed::Box<
            dyn ::core::future::Future<Output = #output> + ::core::marker::Send + #future
        >>
    };

    if let Some(block) = block {
        // Errors point to the body, such as that the future is not `Send`.
        let body = Span::mixed_site().located_at(block.brace_token.span.join());
        *block = parse_quote_spanned! {body=>
            {
                ::std::boxed::Box::pin(async move {
                    // Never happens, but says what the future gives: with that a
                    // `return` may turn an `Arc<Client>` into an `Arc<dyn Gateway>`.
                    if let ::core::option::Option::Some(given) = ::core::option::Option::None::<#output> {
                        return given;
                    }
                    #(#kept)*
                    // The body may end in a `panic!`.
                    #[allow(clippy::diverging_sub_expression)]
                    let given: #output = #block;
                    #[allow(unreachable_code)]
                    given
                })
            }
        };
    }
    Ok(())
}

/// An error that points to `what`.
fn refuse<T>(what: impl ToTokens, why: &str) -> syn::Result<T> {
    Err(Error::new_spanned(what, why))
}

/// The lifetime of the future, and of all that it borrows.
fn lifetime() -> Lifetime {
    Lifetime::new("'future", Span::mixed_site())
}

/// Gives every reference that does not say how long it lives the lifetime of
/// the future.
struct OfTheFuture;

impl VisitMut for OfTheFuture {
    fn visit_receiver_kind_mut(&mut self, receiver: &mut ReceiverKind) {
        if let ReceiverKind::Reference(_, of @ None, _) = receiver {
            *of = Some(lifetime());
        }
        visit_mut::visit_receiver_kind_mut(self, receiver);
    }

    fn visit_type_reference_mut(&mut self, reference: &mut TypeReference) {
        reference.lifetime.get_or_insert_with(lifetime);
        visit_mut::visit_type_reference_mut(self, reference);
    }

    fn visit_lifetime_mut(&mut self, of: &mut Lifetime) {
        if of.ident == "_" {
            *of = lifetime();
        }
    }

    // `fn(&str)` and `Fn(&str)` take a reference with any lifetime.
    fn visit_type_fn_ptr_mut(&mut self, _: &mut TypeFnPtr) {}
    fn visit_parenthesized_generic_arguments_mut(&mut self, _: &mut ParenthesizedGenericArguments) {}
}
