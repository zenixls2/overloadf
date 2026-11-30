use proc_macro2::{TokenStream, TokenTree};
use std::collections::HashMap;
use syn::parse::{Parse, ParseStream, Result};
use syn::visit_mut::{self, VisitMut};
use syn::{Ident, ItemFn, Type};

struct Alternative {
    ty: Type,
    operation: TokenStream,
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
                if input.peek(Token![->]) {
                    input.parse::<Token![->]>()?;
                    while !input.is_empty() && !input.peek(Token![|]) && !input.peek(Token![,]) {
                        operation.extend(std::iter::once(input.parse::<TokenTree>()?));
                    }
                    if operation.is_empty() {
                        return Err(input.error("expected an overload argument conversion"));
                    }
                }
                alternatives.push(Alternative { ty, operation });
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

impl VisitMut for Substitute<'_> {
    fn visit_type_mut(&mut self, ty: &mut Type) {
        if let Some(replacement) = type_name(ty).and_then(|name| self.0.get(name)) {
            *ty = replacement.clone();
        } else {
            visit_mut::visit_type_mut(self, ty);
        }
    }
}

impl Alternative {
    fn body_type(&self) -> Type {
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
