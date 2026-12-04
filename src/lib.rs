#![feature(fn_traits, unboxed_closures, const_extern_fn)]
#![no_std]

//! # Overloadf
//!
//! ** Let function overloading possible in rust **
//!
//! With a single attribute on top of the function, you can overload the function with different
//! parameters. Current implementation still has some flaws and todo items, so use at your own
//! risk.
//!
//! This library is based on some unstable features.
//! To use this library, please put the following lines in crate root and the beginning of test
//! files:
//! ```rust,no_run
//! #![feature(fn_traits, unboxed_closures)]
//! ```
//!
//! There are some features that cannot be achieved until now:
//! - unsafe function overloading
//! - const function overloading
//! - different privacy setting on function overloading (will pickup the privacy setting in first
//! function and apply to all)
//! - function overloading inside traits (for limited cases)
//!
//! ## Examples:
//! simple one:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//!
//! use overloadf::*;
//!
//! #[overload]
//! pub fn xdd() -> i32 {
//!     5_i32
//! }
//!
//! #[overload]
//! pub fn xdd(number: i32) -> i32 {
//!     number * 3
//! }
//!
//! #[overload]
//! pub fn xdd(number: u8) {
//!     println!("{}", number);
//! }
//!
//! #[overload]
//! pub unsafe fn xdd(number: &u64) -> u64 {
//!     let n = number as *const u64;
//!     *n * 4
//! }
//!
//! assert_eq!(xdd(3_i32), 9_i32);
//! let c: &u64 = &6_u64;
//! assert_eq!(xdd(c), 24_u64); // unsafe function is not supported.
//! assert_eq!(xdd(), 5_i32);
//! ```
//!
//! with generic and custom type:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//!
//! use overloadf::*;
//! use std::ops::MulAssign;
//! use std::fmt::Debug;
//! #[overload]
//! pub fn xdd<T: Copy + Debug + MulAssign<i32>>(mut number: T) -> T
//! where
//!     T: PartialEq,
//! {
//!     println!("number {:?}", number);
//!     number *= 3_i32;
//!     number
//! }
//!
//! struct ABC;
//! impl Debug for ABC {
//!     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
//!         write!(f, "xdddd")
//!     }
//! }
//!
//! #[overload]
//! pub fn xdd(number: ABC) -> () {
//!     println!("number {:?}", number);
//! }
//! let aa = 123;
//! assert_eq!(xdd(aa), 369);
//! assert_eq!(xdd(ABC), ());
//! ```
//! async / await:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//!
//! #[overload]
//! pub async fn xdd(number: i32) -> i32 {
//!     number + 3
//! }
//! #[overload]
//! pub async fn xdd(number: i64) -> i64 {
//!     number + 4
//! }
//! assert_eq!(futures::executor::block_on(xdd(3_i32)), 6);
//! assert_eq!(futures::executor::block_on(xdd(3_i64)), 7);
//! ```
//!
//! type conflict might happen if generic overlaps with the definition of implemented types:
//! ```rust,compile_fail
//! #![feature(fn_traits, unboxed_closures)]
//!
//! use overloadf::*;
//! use std::ops::Mul;
//! use std::fmt::Debug;
//! #[overload]
//! pub fn xdd(number: i32) -> i32 {
//!     number * 2
//! }
//! #[overload]
//! pub fn xdd<T: Copy + Debug + Mul<i32>>(number: T) -> T {
//!     number * 3_i32
//! }
//! ```
//!
//! for trait methods (notice that trait for overload must inherit Sized):
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload]
//! trait Xdd: Sized {
//!     fn new(input: i32) -> Self;
//!     fn new(input :u32) -> Self;
//! }
//! struct Haha {
//!     a: u32,
//!     b: i32,
//! }
//! #[overload]
//! impl Xdd for Haha {
//!     fn new(b: i32) -> Self {
//!         Self {
//!             a: 1,
//!             b,
//!         }
//!     }
//!     fn new(a: u32) -> Self {
//!         Self {
//!             a,
//!             b: 2,
//!         }
//!     }
//! }
//! let haha = Haha::new(12_i32);
//! assert_eq!(haha.a, 1_u32);
//! assert_eq!(haha.b, 12_i32);
//! let haha = Haha::new(9_u32);
//! assert_eq!(haha.a, 9_u32);
//! assert_eq!(haha.b, 2_i32);
//! ```
//!
//! dynamic trait object implementation:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! trait Xdd: 'static {}
//!
//! #[overload]
//! impl dyn Xdd {
//!     fn abc(&self, c: i32) -> i32 {
//!         c
//!     }
//!     fn abc(&self, c: u32) -> u32 {
//!         c
//!     }
//! }
//!
//! impl<T: 'static + ?Sized> Xdd for T {}
//! let obj = (&3_i32 as &(dyn Xdd));
//! // here we lost the syntax sugar of calling obj.abc(c) directly
//! assert_eq!(Xdd::abc(obj, 3_i32), 3_i32);
//! assert_eq!(Xdd::abc(obj, 3_u32), 3_u32);
//! ```
//!
//! trait with generics:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload]
//! trait Xdd<T: Sized>: Sized {
//!     type J: Into<i32>;
//!     fn new(input: i32) -> T where T: Debug;
//!     // trait function with default implementation
//!     fn new(input: u32) -> String {
//!         "please use new(input1, input2) instead".to_string()
//!     }
//!     fn new<I: Into<u32>>(input1: I, input2: Self::J) -> T where T: Debug;
//! }
//! #[derive(Debug)]
//! struct Haha {
//!     a: u32,
//!     b: i32,
//! }
//! #[overload]
//! impl Xdd<Haha> for Haha {
//!     type J = i32;
//!     fn new(b: i32) -> Haha {
//!         Self {
//!             a: 1,
//!             b,
//!         }
//!     }
//!     fn new<I: Into<u32>>(a: I, b: Self::J) -> Haha {
//!         Self {
//!             a: a.into(),
//!             b,
//!         }
//!     }
//! }
//! let haha = Haha::new(12_i32);
//! assert_eq!(haha.a, 1_u32);
//! assert_eq!(haha.b, 12_i32);
//! let haha = Haha::new(9_u32, 2_i32);
//! assert_eq!(haha.a, 9_u32);
//! assert_eq!(haha.b, 2_i32);
//! assert_eq!(Haha::new(3_u32), "please use new(input1, input2) instead".to_string());
//! ```
//!
//! non-trait impl:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[derive(Debug)]
//! pub struct Haha {
//!     a: u32,
//!     b: i32,
//! }
//! #[overload]
//! impl Haha {
//!     pub fn new(b: i32) -> Self {
//!         Self {
//!             a: 1,
//!             b,
//!         }
//!     }
//!     pub fn new(a: u32) -> Self {
//!         Self {
//!             a,
//!             b: 2,
//!         }
//!     }
//!     // self in function parameter will be converted to associated type
//!     // that means no more syntax sugar like haha.normal()
//!     pub fn normal(&self) -> String {
//!         format!("{:?}", self)
//!     }
//!     pub fn normal(&self, prefix: &str) -> String {
//!         format!("{} {:?}", prefix, self)
//!     }
//!     // function without overloading is not influenced
//!     pub fn display(&self) -> String {
//!         format!("{:?}", self)
//!     }
//! }
//! let haha = Haha::new(12_i32);
//! assert_eq!(haha.a, 1_u32);
//! assert_eq!(haha.b, 12_i32);
//! let haha = Haha::new(9_u32);
//! assert_eq!(haha.a, 9_u32);
//! assert_eq!(haha.b, 2_i32);
//! assert_eq!(Haha::normal(&haha), "Haha { a: 9, b: 2 }");
//! assert_eq!(Haha::normal(&haha, "abc"), "abc Haha { a: 9, b: 2 }");
//! assert_eq!(haha.display(), "Haha { a: 9, b: 2 }");
//! ```
//!
//! default attribute:
//!
//! in functions(not yet for traits), now you could decorate parameters with default values.
//! the reason why we don't support `parameter = value` syntax directly is that in derived
//! `TokenStream`, values inside will go through compiler first for syntax check.
//! The default value syntax will be treated as a compile error and forbid us from parsing
//! and generating valid Tokens.
//!
//! example:
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload]
//! fn xdd(#[default(= 5_i32)] a: i32, #[default(= 32_u64)] b: u64) -> u64 { b - (a as u64) }
//! assert_eq!(xdd(3_i32), 29_u64);
//! assert_eq!(xdd(4_i32, 4_u64), 0);
//! assert_eq!(xdd(), 27_u64);
//! // compile error: expect i32 found u64
//! // assert_eq!(xdd(6_u64), 1_u64);
//! ```
//!
//! ```rust
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload]
//! fn xdd(#[default(= 5_i32)] a: i32, b: u8, #[default(= 32_u64)] c: u64) -> u64 { c + (b as u64) - (a as u64) }
//! assert_eq!(xdd(4_i32, 7_u8), 35_u64);
//! assert_eq!(xdd(3_u8), 30_u64);
//! ```
// cargo-readme stops here; the template contains a condensed version of the examples below.
//!
//! ## Multiple types in one definition
//!
//! Use `|` to list alternative types for a placeholder. Lists are paired by
//! position, and a singleton list is reused for every overload.
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//!
//! #[overload(T: u64 | u8)]
//! fn triple(number: T) -> T { number * 3 }
//!
//! #[overload(T: u64 | &u64, V: u64)]
//! fn triple_owned(number: T) -> V { number * 3 }
//!
//! assert_eq!(triple(2_u64), 6_u64);
//! assert_eq!(triple(2_u8), 6_u8);
//! assert_eq!(triple_owned(2_u64), 6);
//! assert_eq!(triple_owned(&2_u64), 6);
//!
//! #[overload(T: u8 | u16, V: u32 | u64)]
//! fn paired(value: T, offset: V, #[default(= 1)] scale: V) -> V {
//!     (value as V + offset) * scale
//! }
//! assert_eq!(paired(2_u8, 3_u32), 5_u32);
//! assert_eq!(paired(2_u16, 3_u64, 2_u64), 10_u64);
//! ```
//!
//! Placeholders can also qualify associated functions and constants:
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//!
//! #[overload(T: u8 | u16)]
//! fn reset<T: Default>(_value: T) -> T { T::default() }
//!
//! struct T;
//! impl T { const MAX: u32 = 0; }
//!
//! #[overload(T: u8 | u16)]
//! fn maximum(_value: T) -> u32 { T::MAX as u32 }
//!
//! #[overload(U: Vec<u8> | (u16, u16))]
//! fn empty(_value: U) -> U { U::default() }
//!
//! assert_eq!(reset(42_u8), 0_u8);
//! assert_eq!(reset(42_u16), 0_u16);
//! assert_eq!(maximum(0_u8), 255);
//! assert_eq!(maximum(0_u16), 65535);
//! assert_eq!(empty(vec![1_u8]), Vec::<u8>::new());
//! assert_eq!(empty((1_u16, 2_u16)), (0, 0));
//! ```
//!
//! A conversion following `->` shadows each named argument of that placeholder
//! before the function body runs. Prefix operators such as `*` and suffix
//! expressions such as `.clone()` are supported. For references, dereferencing
//! or cloning also substitutes the referenced type for the return placeholder.
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//!
//! #[overload(T: u64 | &u8 -> * | &String -> .clone())]
//! fn owned(value: T) -> T { value }
//!
//! assert_eq!(owned(5_u64), 5_u64);
//! assert_eq!(owned(&5_u8), 5_u8);
//! assert_eq!(owned(&String::from("hello")), String::from("hello"));
//! ```
//!
//! Use `=> Type` after a conversion to specify its result type explicitly.
//! For example, cloning a reference to a non-Clone value preserves the reference.
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//!
//! #[overload(T: &'a str -> .clone() => &'a str)]
//! fn borrowed<'a>(value: T) -> T { value }
//! assert_eq!(borrowed("hello"), "hello");
//!
//! struct Value;
//! impl Value {
//!     fn convert<A: Default, B: Default>(self) -> (A, B) {
//!         (A::default(), B::default())
//!     }
//! }
//! #[overload(T: Value -> .convert::<u8, u16>() => (u8, u16) | (u8, u16))]
//! fn converted(value: T) -> T { value }
//! assert_eq!(converted(Value), (0, 0));
//! assert_eq!(converted((1_u8, 2_u16)), (1, 2));
//! ```
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: u8 | u16)]
//! fn with_default(value: T, #[default(= 0 as T)] offset: T) -> T {
//!     fn identity<T>(x: T) -> T { x }
//!     identity(value + offset)
//! }
//! assert_eq!(with_default(4_u8), 4_u8);
//! assert_eq!(with_default(4_u16, 3_u16), 7_u16);
//! ```
//!
//! Lists with different non-singleton lengths are rejected.
//!
//! ```compile_fail
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: u8 | u16, V: u8 | u16 | u32)]
//! fn invalid(a: T, b: V) {}
//! ```

//! Associated types of placeholders require explicit trait qualification:
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! trait HasAssoc { type Associated; }
//! impl HasAssoc for u8 { type Associated = u32; }
//! impl HasAssoc for u16 { type Associated = u64; }
//! #[overload(T: u8 | u16)]
//! fn assoc<T: HasAssoc>(_: T, x: <T as HasAssoc>::Associated)
//!     -> <T as HasAssoc>::Associated { x }
//! assert_eq!(assoc(0_u8, 1_u32), 1_u32);
//! assert_eq!(assoc(0_u16, 2_u64), 2_u64);
//! ```
//!
//! ```compile_fail
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! trait HasAssoc { type Associated; }
//! impl HasAssoc for u8 { type Associated = u32; }
//! #[overload(T: u8)]
//! fn assoc<T: HasAssoc>(_: T, x: T::Associated) -> T::Associated { x }
//! ```
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! struct Value;
//! impl Value {
//!     fn convert<T: Default>(self) -> T { T::default() }
//! }
//! #[overload(T: u8 | u16, V: Value -> .convert::<T>() => T)]
//! fn converted(_tag: T, value: V) -> T { value }
//! assert_eq!(converted(1_u8, Value), 0_u8);
//! assert_eq!(converted(1_u16, Value), 0_u16);
//!
//! trait InputMarker {}
//! impl InputMarker for &'static str {}
//! #[overload(T: &'static str -> .len() => usize)]
//! fn length<T: InputMarker>(value: T) -> T { value }
//! assert_eq!(length("hello"), 5);
//! ```
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: u8 | u16)]
//! fn pair(value: T) -> Vec<T> {
//!     let values = vec![value, 0 as T];
//!     {
//!         type T = ();
//!         let _: T = ();
//!     }
//!     {
//!         use std::string::String as T;
//!         let _: T = T::new();
//!     }
//!     values
//! }
//! assert_eq!(pair(1_u8), vec![1_u8, 0]);
//! assert_eq!(pair(2_u16), vec![2_u16, 0]);
//! ```

//! Nested type alternatives, constructor paths, and local modules:
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: Vec<U>, U: u8 | u16)]
//! fn nested<T, U>(value: T, _tag: U) -> T {
//!     mod inner {
//!         pub struct T;
//!         pub fn make() -> T { T }
//!     }
//!     let _ = inner::make();
//!     value
//! }
//! assert_eq!(nested(vec![1_u8], 0_u8), vec![1_u8]);
//! assert_eq!(nested(vec![2_u16], 0_u16), vec![2_u16]);
//!
//! struct A { x: u8 }
//! struct B { x: u8 }
//! #[overload(T: A | B)]
//! fn copy(value: T) -> T { T { x: value.x } }
//! assert_eq!(copy(A { x: 1 }).x, 1);
//! assert_eq!(copy(B { x: 2 }).x, 2);
//!
//! enum E { V(u8) }
//! #[overload(T: E)]
//! fn get(T::V(n): T) -> u8 { n }
//! assert_eq!(get(E::V(3)), 3);
//!
//! enum F { V { x: u8 } }
//! #[overload(T: F)]
//! fn rebuild(T::V { x }: T) -> T { T::V { x } }
//! let F::V { x } = rebuild(F::V { x: 4 });
//! assert_eq!(x, 4);
//! ```
//!
//! ```
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: str | [u8])]
//! fn size<T: ?Sized>(value: &T) -> usize { std::mem::size_of_val(value) }
//! assert_eq!(size("abc"), 3);
//! assert_eq!(size(&[1_u8, 2][..]), 2);
//! #[overload(T: str)]
//! fn where_size<T, U: ?Sized>(value: &T, other: &U) -> usize
//! where T: ?Sized + std::fmt::Debug {
//!     std::mem::size_of_val(value) + std::mem::size_of_val(other)
//! }
//! assert_eq!(where_size("abc", "de"), 5);
//! ```
//!
//! Cyclic type mappings are rejected:
//!
//! ```compile_fail
//! #![feature(fn_traits, unboxed_closures)]
//! use overloadf::*;
//! #[overload(T: Vec<U>, U: T)]
//! fn cyclic(value: T) -> T { value }
//! ```

pub extern crate overloadf_derive;
pub use overloadf_derive::overload;
