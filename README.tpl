[![Crates.io](https://img.shields.io/crates/v/overloadf.svg)](https://crates.io/crates/overloadf)
[![License](https://img.shields.io/crates/l/overloadf)](LICENSE-MIT)
{{badges}}

# {{crate}} version - {{version}}

{{readme}}

## Multiple types in one definition

Use `|` to list alternative types for a placeholder. Lists are paired by
position, and a singleton list is reused for every overload.

```rust
#![feature(fn_traits, unboxed_closures)]
use overloadf::*;

#[overload(T: u64 | u8)]
fn triple(number: T) -> T { number * 3 }

#[overload(T: u64 | &u64, V: u64)]
fn triple_owned(number: T) -> V { number * 3 }

assert_eq!(triple(2_u64), 6_u64);
assert_eq!(triple(2_u8), 6_u8);
assert_eq!(triple_owned(&2_u64), 6);
```

A conversion following `->` shadows each named argument of that placeholder
before the function body runs. Prefix operators such as `*` and suffix
expressions such as `.clone()` are supported. For references, dereferencing
or cloning also substitutes the referenced type for the return placeholder.

```rust
#[overload(T: u64 | &u8 -> * | &String -> .clone())]
fn owned(value: T) -> T { value }

assert_eq!(owned(5_u64), 5_u64);
assert_eq!(owned(&5_u8), 5_u8);
assert_eq!(owned(&String::from("hello")), String::from("hello"));
```

Use `=> Type` to specify a conversion's result type explicitly, including
when `.clone()` clones the reference rather than its referent:

```rust
#[overload(T: &'a str -> .clone() => &'a str)]
fn borrowed<'a>(value: T) -> T { value }

assert_eq!(borrowed("hello"), "hello");
```

For conversions that return borrowed values, specify the lifetime in the
input and result types.

Generic bounds apply to input types before conversion. Associated types
must be explicitly qualified (for example, `<T as Iterator>::Item`).
Placeholders in expression arguments to common macros such as `vec!` and
`assert_eq!` are specialized; for other macros, move placeholder-dependent
expressions outside the macro. Local type declarations and explicit imports
shadow placeholders within their block.

Type alternatives can reference other placeholders, such as
`#[overload(T: Vec<U>, U: u8 | u16)]`. Cyclic mappings are rejected.

Lists with different non-singleton lengths are rejected. Raw pointer types
must use Rust's `*const` or `*mut` syntax, and their dereferencing requires
an unsafe context.

### License

Licensed under

* MIT license ([LICENSE-MIT](LICENSE-MIT) or https://opensource.org/licences/MIT)

### Contribution

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, shall be licensed as above,
without any additional terms or conditions.
