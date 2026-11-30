use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::HashMap;
use syn::parse::{Parse, ParseStream, Result};
use syn::visit_mut::{self, VisitMut};
use syn::{Ident, ItemFn, Type};

struct Alternative {
    ty: Type,
    operation: TokenStream,
    result_type: Option<Type>,
}

fn parse_operation(input: ParseStream) -> Result<TokenStream> {
    let mut operation = TokenStream::new();
    while !input.is_empty()
        && !input.peek(Token![|])
        && !input.peek(Token![,])
        && !input.peek(Token![=>])
    {
        let turbofish = input.fork();
        if turbofish.parse::<Token![::]>().is_ok() && turbofish.peek(Token![<]) {
            input.parse::<Token![::]>()?.to_tokens(&mut operation);
            input
                .parse::<syn::AngleBracketedGenericArguments>()?
                .to_tokens(&mut operation);
        } else {
            operation.extend(std::iter::once(input.parse::<TokenTree>()?));
        }
    }
    if operation.is_empty() {
        return Err(input.error("expected an overload argument conversion"));
    }
    Ok(operation)
}

pub struct TypeVariants(Vec<(Ident, Vec<Alternative>)>);

impl Parse for TypeVariants {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut mappings = Vec::new();
        while !input.is_empty() {
            let name: Ident = input.parse()?;
            if mappings.iter().any(|(key, _)| key == &name) {
                return Err(syn::Error::new(name.span(), "duplicate overload type"));
            }
            input.parse::<Token![:]>()?;
            let mut alternatives = Vec::new();
            loop {
                let ty = input.parse()?;
                let mut operation = TokenStream::new();
                let mut result_type = None;
                if input.peek(Token![->]) {
                    input.parse::<Token![->]>()?;
                    operation = parse_operation(input)?;
                    if input.peek(Token![=>]) {
                        input.parse::<Token![=>]>()?;
                        result_type = Some(input.parse()?);
                    }
                }
                alternatives.push(Alternative {
                    ty,
                    operation,
                    result_type,
                });
                if !input.peek(Token![|]) {
                    break;
                }
                input.parse::<Token![|]>()?;
            }
            mappings.push((name, alternatives));
            if input.is_empty() {
                break;
            }
            input.parse::<Token![,]>()?;
        }
        let count = mappings
            .iter()
            .map(|(_, types)| types.len())
            .max()
            .unwrap_or(0);
        for (name, types) in &mappings {
            if types.len() != 1 && types.len() != count {
                return Err(syn::Error::new(
                    name.span(),
                    "overload type lists must have equal lengths or contain a single type",
                ));
            }
        }
        Ok(Self(mappings))
    }
}

fn type_name(ty: &Type) -> Option<&Ident> {
    if let Type::Path(path) = ty {
        if path.qself.is_none() {
            return path.path.get_ident();
        }
    }
    None
}

struct Substitute<'a>(&'a HashMap<Ident, Type>);

impl Substitute<'_> {
    fn excluding(&self, generics: &syn::Generics) -> HashMap<Ident, Type> {
        let mut types = self.0.clone();
        for param in generics.type_params() {
            types.remove(&param.ident);
        }
        for param in generics.const_params() {
            types.remove(&param.ident);
        }
        types
    }

    fn qualify_path(&self, qself: &mut Option<syn::QSelf>, path: &mut syn::Path) {
        if qself.is_some() || path.leading_colon.is_some() || path.segments.len() < 2 {
            return;
        }
        let first = path.segments.first().unwrap();
        if !first.arguments.is_empty() {
            return;
        }
        if let Some(replacement) = self.0.get(&first.ident) {
            // `<Type>::item` also works for references, tuples and generic types.
            *qself = Some(syn::QSelf {
                lt_token: Default::default(),
                ty: Box::new(replacement.clone()),
                position: 0,
                as_token: None,
                gt_token: Default::default(),
            });
            path.segments = path.segments.iter().skip(1).cloned().collect();
            path.leading_colon = Some(Default::default());
        }
    }
}

impl VisitMut for Substitute<'_> {
    fn visit_item_mut(&mut self, item: &mut syn::Item) {
        let generics = match item {
            syn::Item::Fn(item) => &item.sig.generics,
            syn::Item::Struct(item) => &item.generics,
            syn::Item::Enum(item) => &item.generics,
            syn::Item::Union(item) => &item.generics,
            syn::Item::Type(item) => &item.generics,
            syn::Item::Trait(item) => &item.generics,
            syn::Item::TraitAlias(item) => &item.generics,
            syn::Item::Impl(item) => &item.generics,
            syn::Item::Const(item) => &item.generics,
            _ => return visit_mut::visit_item_mut(self, item),
        };
        let types = self.excluding(generics);
        visit_mut::visit_item_mut(&mut Substitute(&types), item);
    }

    fn visit_impl_item_fn_mut(&mut self, item: &mut syn::ImplItemFn) {
        let types = self.excluding(&item.sig.generics);
        visit_mut::visit_impl_item_fn_mut(&mut Substitute(&types), item);
    }

    fn visit_trait_item_fn_mut(&mut self, item: &mut syn::TraitItemFn) {
        let types = self.excluding(&item.sig.generics);
        visit_mut::visit_trait_item_fn_mut(&mut Substitute(&types), item);
    }

    fn visit_impl_item_type_mut(&mut self, item: &mut syn::ImplItemType) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_impl_item_type_mut(&mut Substitute(&types), item);
    }

    fn visit_trait_item_type_mut(&mut self, item: &mut syn::TraitItemType) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_trait_item_type_mut(&mut Substitute(&types), item);
    }

    fn visit_impl_item_const_mut(&mut self, item: &mut syn::ImplItemConst) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_impl_item_const_mut(&mut Substitute(&types), item);
    }

    fn visit_trait_item_const_mut(&mut self, item: &mut syn::TraitItemConst) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_trait_item_const_mut(&mut Substitute(&types), item);
    }

    fn visit_type_mut(&mut self, ty: &mut Type) {
        if let Some(replacement) = type_name(ty).and_then(|name| self.0.get(name)) {
            *ty = replacement.clone();
        } else {
            visit_mut::visit_type_mut(self, ty);
        }
    }

    fn visit_expr_path_mut(&mut self, path: &mut syn::ExprPath) {
        visit_mut::visit_expr_path_mut(self, path);
        self.qualify_path(&mut path.qself, &mut path.path);
    }

    fn visit_type_path_mut(&mut self, path: &mut syn::TypePath) {
        visit_mut::visit_type_path_mut(self, path);
        self.qualify_path(&mut path.qself, &mut path.path);
    }
}

impl Alternative {
    fn body_type(&self) -> Type {
        if let Some(ty) = &self.result_type {
            return ty.clone();
        }
        let mut ty = self.ty.clone();
        let operation = self.operation.to_string();
        let tokens: Vec<_> = self.operation.clone().into_iter().collect();
        if matches!(tokens.as_slice(),
            [TokenTree::Punct(dot), TokenTree::Ident(name), TokenTree::Group(args)]
                if dot.as_char() == '.' && name == "clone"
                    && args.delimiter() == proc_macro2::Delimiter::Parenthesis
                    && args.stream().is_empty())
        {
            if let Type::Reference(reference) = ty {
                return *reference.elem;
            }
        } else if !operation.is_empty() && operation.chars().all(|c| c == '*' || c == ' ') {
            for _ in operation.chars().filter(|&c| c == '*') {
                ty = match ty {
                    Type::Reference(reference) => *reference.elem,
                    Type::Ptr(pointer) => *pointer.elem,
                    other => other,
                };
            }
        }
        ty
    }

    fn conversion(&self, pat: &syn::Pat) -> Result<syn::Stmt> {
        let binding = match pat {
            syn::Pat::Ident(binding) if binding.by_ref.is_none() && binding.subpat.is_none() => {
                binding
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    pat,
                    "overload conversions require a named argument",
                ))
            }
        };
        let name = &binding.ident;
        let operation = &self.operation;
        let expression = if matches!(operation.clone().into_iter().next(), Some(TokenTree::Punct(p)) if p.as_char() == '.')
        {
            quote!(#name #operation)
        } else {
            quote!(#operation #name)
        };
        let expression: syn::Expr = syn::parse2(expression)?;
        if let Some(ty) = &self.result_type {
            return Ok(parse_quote!(let #binding: #ty = #expression;));
        }
        Ok(parse_quote!(let #binding = #expression;))
    }
}

impl TypeVariants {
    pub fn expand(&self, ast: ItemFn) -> Result<Vec<ItemFn>> {
        let count = self
            .0
            .iter()
            .map(|(_, types)| types.len())
            .max()
            .unwrap_or(0);
        let mut functions = Vec::new();
        for index in 0..count {
            let selected: HashMap<_, _> = self
                .0
                .iter()
                .map(|(name, types)| {
                    (
                        name.clone(),
                        &types[if types.len() == 1 { 0 } else { index }],
                    )
                })
                .collect();
            let input_types = selected
                .iter()
                .map(|(name, alternative)| (name.clone(), alternative.ty.clone()))
                .collect();
            let body_types = selected
                .iter()
                .map(|(name, alternative)| (name.clone(), alternative.body_type()))
                .collect();
            let mut function = ast.clone();
            let mut conversions = Vec::new();
            for argument in &mut function.sig.inputs {
                if let syn::FnArg::Typed(argument) = argument {
                    if let Some(alternative) =
                        type_name(&argument.ty).and_then(|name| selected.get(name))
                    {
                        if !alternative.operation.is_empty() {
                            conversions.push(alternative.conversion(&argument.pat)?);
                        }
                    }
                    Substitute(&input_types).visit_type_mut(&mut argument.ty);
                    for attr in &mut argument.attrs {
                        if attr.path().is_ident("default") {
                            let mut assign: crate::fn_struct::Assign = attr.parse_args()?;
                            Substitute(&input_types).visit_expr_mut(&mut assign.right);
                            if let syn::Meta::List(list) = &mut attr.meta {
                                list.tokens = assign.into_token_stream();
                            }
                        }
                    }
                }
            }
            let parameters = std::mem::take(&mut function.sig.generics.params);
            for parameter in parameters {
                if let syn::GenericParam::Type(ty) = &parameter {
                    if selected.contains_key(&ty.ident) {
                        if !ty.bounds.is_empty() {
                            let name = &ty.ident;
                            let bounds = &ty.bounds;
                            function
                                .sig
                                .generics
                                .make_where_clause()
                                .predicates
                                .push(parse_quote!(#name: #bounds));
                        }
                        continue;
                    }
                }
                function.sig.generics.params.push(parameter);
            }
            let mut substitute = Substitute(&body_types);
            substitute.visit_generics_mut(&mut function.sig.generics);
            substitute.visit_return_type_mut(&mut function.sig.output);
            substitute.visit_block_mut(&mut function.block);
            conversions.append(&mut function.block.stmts);
            function.block.stmts = conversions;
            functions.push(function);
        }
        Ok(functions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_qualified_type_paths() {
        let types = HashMap::from([
            (parse_quote!(T), parse_quote!(Vec<u8>)),
            (parse_quote!(U), parse_quote!(u16)),
        ]);
        let mut ty: Type = parse_quote!(T::Associated<U>);
        Substitute(&types).visit_type_mut(&mut ty);
        assert_eq!(ty, parse_quote!(<Vec<u8>>::Associated<u16>));

        let mut ty: Type = parse_quote!(<T as Trait<U>>::Associated);
        Substitute(&types).visit_type_mut(&mut ty);
        assert_eq!(ty, parse_quote!(<Vec<u8> as Trait<u16>>::Associated));

        let mut ty: Type = parse_quote!(module::T::Associated);
        Substitute(&types).visit_type_mut(&mut ty);
        assert_eq!(ty, parse_quote!(module::T::Associated));
    }
}
