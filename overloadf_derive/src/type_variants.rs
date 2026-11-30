use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::cell::RefCell;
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

struct Substitute<'a>(
    &'a HashMap<Ident, Type>,
    &'a RefCell<Option<syn::Error>>,
    Option<&'a RefCell<Vec<Ident>>>,
);

impl Substitute<'_> {
    fn replacement(&self, name: &Ident) -> Option<Type> {
        let mut ty = self.0.get(name)?.clone();
        if let Some(stack) = self.2 {
            if stack.borrow().contains(name) {
                self.error(syn::Error::new(name.span(), "cyclic overload type mapping"));
                return None;
            }
            stack.borrow_mut().push(name.clone());
            Substitute(self.0, self.1, self.2).visit_type_mut(&mut ty);
            stack.borrow_mut().pop();
        }
        Some(ty)
    }

    fn constructor_path(&self, qself: &mut Option<syn::QSelf>, path: &mut syn::Path) {
        if qself.is_some() || path.leading_colon.is_some() {
            return;
        }
        let first = path.segments.first().unwrap();
        if !first.arguments.is_empty() {
            return;
        }
        if let Some(replacement) = self.replacement(&first.ident) {
            if let Type::Path(replacement) = replacement {
                if replacement.qself.is_none() {
                    let mut concrete = replacement.path;
                    for segment in &mut concrete.segments {
                        if let syn::PathArguments::AngleBracketed(args) = &mut segment.arguments {
                            args.colon2_token = Some(Default::default());
                        }
                    }
                    concrete
                        .segments
                        .extend(path.segments.iter().skip(1).cloned());
                    *path = concrete;
                    return;
                }
            }
            self.error(syn::Error::new(
                first.ident.span(),
                "overload constructor requires a concrete path type",
            ));
        }
    }

    fn error(&self, error: syn::Error) {
        let mut errors = self.1.borrow_mut();
        if let Some(previous) = errors.as_mut() {
            previous.combine(error);
        } else {
            *errors = Some(error);
        }
    }

    fn exclude_import(
        types: &mut HashMap<Ident, Type>,
        tree: &syn::UseTree,
        parent: Option<&Ident>,
    ) {
        match tree {
            syn::UseTree::Path(path) => Self::exclude_import(types, &path.tree, Some(&path.ident)),
            syn::UseTree::Name(name) => {
                let name = if name.ident == "self" {
                    parent.unwrap_or(&name.ident)
                } else {
                    &name.ident
                };
                types.remove(name);
            }
            syn::UseTree::Rename(rename) => {
                types.remove(&rename.rename);
            }
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    Self::exclude_import(types, tree, parent);
                }
            }
            _ => {}
        }
    }

    fn macro_placeholder(&self, tokens: TokenStream) -> Option<Ident> {
        for token in tokens {
            match token {
                TokenTree::Ident(name) if self.0.contains_key(&name) => return Some(name),
                TokenTree::Group(group) => {
                    if let Some(name) = self.macro_placeholder(group.stream()) {
                        return Some(name);
                    }
                }
                _ => {}
            }
        }
        None
    }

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
        if let Some(replacement) = self.replacement(&first.ident) {
            // `<Type>::item` also works for references, tuples and generic types.
            *qself = Some(syn::QSelf {
                lt_token: Default::default(),
                ty: Box::new(replacement),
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
    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        let mut types = self.0.clone();
        for stmt in &block.stmts {
            if let syn::Stmt::Item(item) = stmt {
                let name = match item {
                    syn::Item::Type(item) => &item.ident,
                    syn::Item::Struct(item) => &item.ident,
                    syn::Item::Enum(item) => &item.ident,
                    syn::Item::Union(item) => &item.ident,
                    syn::Item::Trait(item) => &item.ident,
                    syn::Item::TraitAlias(item) => &item.ident,
                    syn::Item::Mod(item) => &item.ident,
                    syn::Item::ExternCrate(item) => {
                        item.rename.as_ref().map_or(&item.ident, |(_, name)| name)
                    }
                    syn::Item::Use(item) => {
                        Self::exclude_import(&mut types, &item.tree, None);
                        continue;
                    }
                    _ => continue,
                };
                types.remove(name);
            }
        }
        visit_mut::visit_block_mut(&mut Substitute(&types, self.1, self.2), block);
    }

    fn visit_macro_mut(&mut self, mac: &mut syn::Macro) {
        use syn::parse::Parser;
        use syn::punctuated::Punctuated;
        let Some(name) = self.macro_placeholder(mac.tokens.clone()) else {
            return;
        };
        // Arbitrary macros can interpret their tokens as types, patterns or a DSL.
        // Only parse arguments of macros with known expression syntax.
        let expression_macro = mac.path.segments.last().is_some_and(|segment| {
            matches!(
                segment.ident.to_string().as_str(),
                "vec"
                    | "assert"
                    | "assert_eq"
                    | "assert_ne"
                    | "debug_assert"
                    | "debug_assert_eq"
                    | "debug_assert_ne"
                    | "format"
                    | "format_args"
                    | "print"
                    | "println"
                    | "eprint"
                    | "eprintln"
                    | "dbg"
                    | "panic"
                    | "write"
                    | "writeln"
            )
        });
        if !expression_macro {
            self.error(syn::Error::new(name.span(), "cannot specialize placeholder in opaque macro arguments; move the typed expression outside the macro"));
            return;
        }
        if let Ok(mut args) =
            Punctuated::<syn::Expr, Token![,]>::parse_terminated.parse2(mac.tokens.clone())
        {
            for expr in &mut args {
                self.visit_expr_mut(expr);
            }
            mac.tokens = args.into_token_stream();
        } else if let Ok(mut args) =
            Punctuated::<syn::Expr, Token![;]>::parse_separated_nonempty.parse2(mac.tokens.clone())
        {
            for expr in &mut args {
                self.visit_expr_mut(expr);
            }
            mac.tokens = args.into_token_stream();
        } else if let Some(name) = self.macro_placeholder(mac.tokens.clone()) {
            self.error(syn::Error::new(name.span(), "cannot specialize placeholder in non-expression macro arguments; move the typed expression outside the macro"));
        }
    }

    fn visit_item_mut(&mut self, item: &mut syn::Item) {
        let generics = match item {
            syn::Item::Mod(_) => return,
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
        visit_mut::visit_item_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_impl_item_fn_mut(&mut self, item: &mut syn::ImplItemFn) {
        let types = self.excluding(&item.sig.generics);
        visit_mut::visit_impl_item_fn_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_trait_item_fn_mut(&mut self, item: &mut syn::TraitItemFn) {
        let types = self.excluding(&item.sig.generics);
        visit_mut::visit_trait_item_fn_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_impl_item_type_mut(&mut self, item: &mut syn::ImplItemType) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_impl_item_type_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_trait_item_type_mut(&mut self, item: &mut syn::TraitItemType) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_trait_item_type_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_impl_item_const_mut(&mut self, item: &mut syn::ImplItemConst) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_impl_item_const_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_trait_item_const_mut(&mut self, item: &mut syn::TraitItemConst) {
        let types = self.excluding(&item.generics);
        visit_mut::visit_trait_item_const_mut(&mut Substitute(&types, self.1, self.2), item);
    }

    fn visit_type_mut(&mut self, ty: &mut Type) {
        if let Some(replacement) = type_name(ty).and_then(|name| self.replacement(name)) {
            *ty = replacement;
        } else {
            visit_mut::visit_type_mut(self, ty);
        }
    }

    fn visit_expr_path_mut(&mut self, path: &mut syn::ExprPath) {
        visit_mut::visit_expr_path_mut(self, path);
        self.qualify_path(&mut path.qself, &mut path.path);
    }

    fn visit_expr_struct_mut(&mut self, expr: &mut syn::ExprStruct) {
        visit_mut::visit_expr_struct_mut(self, expr);
        self.constructor_path(&mut expr.qself, &mut expr.path);
    }

    fn visit_pat_struct_mut(&mut self, pat: &mut syn::PatStruct) {
        visit_mut::visit_pat_struct_mut(self, pat);
        self.constructor_path(&mut pat.qself, &mut pat.path);
    }

    fn visit_pat_tuple_struct_mut(&mut self, pat: &mut syn::PatTupleStruct) {
        visit_mut::visit_pat_tuple_struct_mut(self, pat);
        self.constructor_path(&mut pat.qself, &mut pat.path);
    }

    fn visit_pat_mut(&mut self, pat: &mut syn::Pat) {
        if let syn::Pat::Path(path) = pat {
            visit_mut::visit_expr_path_mut(self, path);
            self.constructor_path(&mut path.qself, &mut path.path);
        } else {
            visit_mut::visit_pat_mut(self, pat);
        }
    }

    fn visit_type_path_mut(&mut self, path: &mut syn::TypePath) {
        if path.qself.is_none() && path.path.leading_colon.is_none() && path.path.segments.len() > 1
        {
            let first = path.path.segments.first().unwrap();
            if first.arguments.is_empty() && self.0.contains_key(&first.ident) {
                self.error(syn::Error::new(first.ident.span(), "placeholder-associated types require explicit trait qualification, e.g. <T as Trait>::Associated"));
                return;
            }
        }
        visit_mut::visit_type_path_mut(self, path);
    }
}

impl Alternative {
    fn body_type(&self, input_type: &Type) -> Type {
        if let Some(ty) = &self.result_type {
            return ty.clone();
        }
        let mut ty = input_type.clone();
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
            let errors = RefCell::new(None);
            let raw_types: HashMap<_, _> = selected
                .iter()
                .map(|(name, alternative)| (name.clone(), alternative.ty.clone()))
                .collect();
            let input_types: HashMap<_, _> = raw_types
                .keys()
                .map(|name| {
                    let stack = RefCell::new(Vec::new());
                    let ty = Substitute(&raw_types, &errors, Some(&stack))
                        .replacement(name)
                        .unwrap();
                    (name.clone(), ty)
                })
                .collect();
            let body_types = selected
                .iter()
                .map(|(name, alternative)| {
                    let mut ty = alternative.body_type(&input_types[name]);
                    if alternative.result_type.is_some() {
                        Substitute(&input_types, &errors, None).visit_type_mut(&mut ty);
                    }
                    (name.clone(), ty)
                })
                .collect();
            let mut function = ast.clone();
            let mut conversions = Vec::new();
            for argument in &mut function.sig.inputs {
                if let syn::FnArg::Typed(argument) = argument {
                    if let Some(alternative) =
                        type_name(&argument.ty).and_then(|name| selected.get(name))
                    {
                        if !alternative.operation.is_empty() {
                            let mut conversion = alternative.conversion(&argument.pat)?;
                            Substitute(&input_types, &errors, None).visit_stmt_mut(&mut conversion);
                            conversions.push(conversion);
                        }
                    }
                    Substitute(&input_types, &errors, None).visit_pat_mut(&mut argument.pat);
                    Substitute(&input_types, &errors, None).visit_type_mut(&mut argument.ty);
                    for attr in &mut argument.attrs {
                        if attr.path().is_ident("default") {
                            let mut assign: crate::fn_struct::Assign = attr.parse_args()?;
                            Substitute(&input_types, &errors, None)
                                .visit_expr_mut(&mut assign.right);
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
            if let Some(clause) = &mut function.sig.generics.where_clause {
                clause.predicates = std::mem::take(&mut clause.predicates)
                    .into_iter()
                    .filter_map(|mut predicate| {
                        if let syn::WherePredicate::Type(bound) = &mut predicate {
                            if type_name(&bound.bounded_ty).is_some_and(|name| selected.contains_key(name)) {
                                bound.bounds = std::mem::take(&mut bound.bounds)
                                    .into_iter()
                                    .filter(|bound| !matches!(bound, syn::TypeParamBound::Trait(trait_bound) if trait_bound.maybe.is_some()))
                                    .collect();
                                if bound.bounds.is_empty() {
                                    return None;
                                }
                            }
                        }
                        Some(predicate)
                    })
                    .collect();
            }
            let mut substitute = Substitute(&body_types, &errors, None);
            Substitute(&input_types, &errors, None).visit_generics_mut(&mut function.sig.generics);
            substitute.visit_return_type_mut(&mut function.sig.output);
            substitute.visit_block_mut(&mut function.block);
            conversions.append(&mut function.block.stmts);
            function.block.stmts = conversions;
            if let Some(error) = errors.into_inner() {
                return Err(error);
            }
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
        let errors = RefCell::new(None);
        let mut ty: Type = parse_quote!(T::Associated<U>);
        Substitute(&types, &errors, None).visit_type_mut(&mut ty);
        assert!(errors.borrow_mut().take().is_some());

        let mut ty: Type = parse_quote!(<T as Trait<U>>::Associated);
        Substitute(&types, &errors, None).visit_type_mut(&mut ty);
        assert_eq!(ty, parse_quote!(<Vec<u8> as Trait<u16>>::Associated));

        let mut ty: Type = parse_quote!(module::T::Associated);
        Substitute(&types, &errors, None).visit_type_mut(&mut ty);
        assert_eq!(ty, parse_quote!(module::T::Associated));
    }
}
