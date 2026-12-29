//! Typed patches: `#[optionized]` generates the partial counterpart of a struct, and the
//! code that applies, merges, prunes, and completes it.
//!
//! ```rust
//! use optionize::{optionized, Load, Retain, Upgrade};
//!
//! #[optionized]
//! #[derive(Debug, PartialEq)]
//! struct Config {
//!     host: String,
//!     port: u16,
//!     label: Option<String>,
//! }
//!
//! // Every field is an `Option`, and `None` leaves it alone.
//! let mut patch = ConfigOptional {
//!     host: Some("localhost".into()),
//!     port: Some(9090),
//!     label: None,
//! };
//!
//! let mut config = Config { host: "localhost".into(), port: 80, label: Some("web".into()) };
//! patch.retain(&config); // Keep only what changes something.
//! assert_eq!(patch.host, None);
//! config.load(patch);
//! assert_eq!(config, Config { host: "localhost".into(), port: 9090, label: Some("web".into()) });
//!
//! // Only a patch that supplies every field becomes a complete value.
//! let patch = ConfigOptional { host: Some("gateway".into()), port: None, label: Some(None) };
//! let errors = patch.upgrade().unwrap_err();
//! assert_eq!(errors[0].path().to_string(), "port");
//! ```
//!
//! The complete struct is the **subject**; its partial representation is the
//! **object**. By default, the object is called `SubjectOptional`, wraps each field in
//! `Option<Value>`, and has the visibility of the subject.
//! The library supports `no_std` with `alloc`.
//!
//! - [Applying, merging, and converting patches](#applying-merging-and-converting-patches)
//! - [Missing, clearing, and setting values](#missing-clearing-and-setting-values)
//! - [Upgrade defaults](#upgrade-defaults)
//! - [Names and inherited attributes](#names-and-inherited-attributes)
//! - [Skipped fields and partial structs](#skipped-fields-and-partial-structs)
//! - [Generics, markers, tuples, and units](#generics-markers-tuples-and-units)
//! - [Flattened fields](#flattened-fields)
//! - [Nested patches](#nested-patches)
//! - [Converted fields](#converted-fields)
//! - [Existing objects and external subjects](#existing-objects-and-external-subjects)
//! - [Borrowed objects](#borrowed-objects)
//! - [Retaining changes](#retaining-changes)
//! - [Validation and errors](#validation-and-errors)
//! - [Crate paths](#crate-paths)
//!
//! [`optionized`] lists every option of `#[optionize(...)]`.
//!
//! ## Applying, merging, and converting patches
//!
//! Import the traits for the operations you use. On objects, [`Merge`] provides `merge`
//! and `is_empty`, [`Retain`] provides `retain`, [`Patch`] provides `patch`, [`TryPatch`]
//! provides `try_patch`, and [`Upgrade`] provides `validate` and `upgrade`. On subjects,
//! [`Load`] provides `load`, [`TryLoad`] provides `try_load`, and [`Downgrade`] provides
//! `downgrade`.
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Upgrade, Merge, Patch, TryPatch};
//!
//! #[optionized]
//! #[derive(Debug, PartialEq)]
//! struct Config {
//!     host: String,
//!     port: u16,
//! }
//!
//! let mut config = Config { host: "localhost".into(), port: 8080 };
//! let mut patch = ConfigOptional { host: Some("gateway".into()), port: None };
//! patch.merge(ConfigOptional { host: None, port: Some(0) });
//! // Incoming None preserves the existing update; Some(0) is a real update.
//! assert_eq!(patch.host.as_deref(), Some("gateway"));
//! patch.patch(&mut config);
//! assert_eq!(config, Config { host: "gateway".into(), port: 0 });
//!
//! // Loading is the subject-side spelling of patching.
//! config.load(ConfigOptional { host: None, port: Some(9090) });
//! assert_eq!(config.host, "gateway");
//!
//! // `try_patch` and `try_load` also work for objects that can fail to patch.
//! let result = ConfigOptional { host: Some("gateway".into()), port: None }.try_patch(&mut config);
//! assert!(result.is_ok());
//!
//! // Downgrading consumes the subject and fills every managed field.
//! let patch = config.downgrade::<ConfigOptional>();
//! assert_eq!(patch.port, Some(9090));
//! assert!(patch.validate().is_ok());
//! let config = patch.upgrade::<Config>().unwrap();
//! assert_eq!(config.port, 9090);
//!
//! // Both can name the type that they convert to.
//! assert!(config.downgrade::<ConfigOptional>().upgrade::<Config>().is_ok());
//! ```
//!
//! These operations move values; neither the subject nor its fields need `Clone`.
//!
//! If a type maps to several others, name one in the call: `config.downgrade::<Patch>()`,
//! `patch.validate::<Config>()`, or `patch.upgrade::<Config>()`. In generic code, the bound
//! `Config: Optionize<Patch>` stands for all operations; see [`Optionize`].
//!
//! ## Missing, clearing, and setting values
//!
//! A nullable subject field `Option<Value>` becomes `Option<Option<Value>>`.
//! The outer option records whether an update was supplied:
//!
//! | Patch value | Effect on the subject | Complete enough to upgrade? |
//! | --- | --- | --- |
//! | `None` | Leave the field unchanged | No |
//! | `Some(None)` | Clear the field | Yes |
//! | `Some(Some(value))` | Set the field | Yes |
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Upgrade};
//!
//! #[optionized]
//! struct Config { socket_mark: Option<u32> }
//!
//! let mut config = Config { socket_mark: Some(7) };
//! config.load(ConfigOptional { socket_mark: None });
//! assert_eq!(config.socket_mark, Some(7));
//! config.load(ConfigOptional { socket_mark: Some(None) });
//! assert_eq!(config.socket_mark, None);
//! config.load(ConfigOptional { socket_mark: Some(Some(0)) });
//! assert_eq!(config.socket_mark, Some(0));
//!
//! assert!(ConfigOptional { socket_mark: None }.validate().is_err());
//! assert!(ConfigOptional { socket_mark: Some(None) }.upgrade().unwrap().socket_mark.is_none());
//! ```
//!
//! Serde formats need a few attributes to
//! [keep the three states apart](#attributes-for-every-wrapped-field).
//!
//! Ordinary fields have no implicit defaults during upgrading: `None` is missing
//! even when the field's type implements `Default`, unless explicitly configured
//! with `#[optionize(default)]` or `default = value` on the field or the struct.
//! Deriving `Default` for an object makes wrapped fields `None`; flattened fields
//! retain their type's default values and still participate in updates. It does
//! not fill the subject's defaults.
//!
//! ## Upgrade defaults
//!
//! `default` says what to use when the update of a field is absent:
//!
//! - `default` is the `Default::default()` of the subject's field.
//! - `default = value` is this value, any expression of the field's type. It is evaluated
//!   each time that the field is missing, and only then.
//! - `default(function)` is the value that the function returns. The function is any expression
//!   that coerces to `fn(&Object) -> FieldType`, such as a path or a non-capturing closure. It
//!   gets a reference to the actual object, including when `object = ...` or `subject = ...`
//!   selects an existing type.
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! struct Config {
//!     name: String,
//!     #[optionize(default(|object| object.name.as_ref().unwrap().len()))]
//!     name_length: usize,
//!     #[optionize(default(label))]
//!     label: String,
//!     #[optionize(default = true)]
//!     reusable: bool,
//!     #[optionize(default = 8080)]
//!     port: u16,
//!     #[optionize(default)]
//!     retries: u32,
//! }
//! fn label(object: &ConfigOptional) -> String { format!("{:?}", object.name) }
//!
//! let patch = ConfigOptional {
//!     name: Some("node".into()),
//!     name_length: None,
//!     label: None,
//!     reusable: Some(false),
//!     port: None,
//!     retries: None,
//! };
//! patch.validate().unwrap(); // Does not evaluate the defaults.
//! let config = patch.upgrade().unwrap();
//! assert_eq!(config.name_length, 4);
//! assert_eq!(config.label, r#"Some("node")"#);
//! assert!(!config.reusable); // A supplied false is preserved.
//! assert_eq!((config.port, config.retries), (8080, 0));
//! ```
//!
//! Upgrading first validates the supplied fields. If validation fails, no default is
//! evaluated. Otherwise, required defaults are evaluated once in declaration
//! order, the struct's first, before any fields are moved out of the object.
//! Every function sees the original patch: defaults computed for earlier fields
//! are not written back into it. Functions must handle other omitted defaulted
//! fields themselves.
//!
//! Defaults only apply during upgrading. They do not change `patch`, `load`,
//! `merge`, `retain`, Serde behavior, or the object's `Default` implementation.
//! A supplied `Some(None)` is an explicit clear and does not trigger a default:
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//! #[optionized]
//! struct Config {
//!     #[optionize(default = Some("fallback".into()))]
//!     note: Option<String>,
//! }
//! assert_eq!(ConfigOptional { note: None }.upgrade().unwrap().note.as_deref(), Some("fallback"));
//! assert_eq!(ConfigOptional { note: Some(None) }.upgrade().unwrap().note, None);
//! ```
//!
//! A nested default returns the **complete child subject**, not its patch. It runs
//! only when the whole child is absent; a supplied child still validates normally:
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//! #[optionized]
//! struct Endpoint { port: u16 }
//! #[optionized]
//! struct Config {
//!     #[optionize(nest, default = Endpoint { port: 8080 })]
//!     endpoint: Endpoint,
//! }
//! assert_eq!(ConfigOptional { endpoint: None }.upgrade().unwrap().endpoint.port, 8080);
//! assert!(ConfigOptional { endpoint: Some(EndpointOptional { port: None }) }.upgrade().is_err());
//! ```
//!
//! On the struct, `default` fills every missing field without a default of its
//! own from the subject's `Default::default()`, like Serde's container `default`.
//! `default = value` and `default(function)` supply the subject instead, which also
//! suits an external one without `Default`; the function is of type
//! `fn(&Object) -> Subject`. The subject is built at most once, only when such a field is
//! missing; skipped fields take their values from it too.
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! #[optionize(default)]
//! struct Config {
//!     host: String,
//!     port: u16,
//!     #[optionize(default = 3)]
//!     retries: u8,
//! }
//!
//! impl Default for Config {
//!     fn default() -> Self {
//!         Self { host: "localhost".into(), port: 8080, retries: 1 }
//!     }
//! }
//!
//! let config = ConfigOptional { host: None, port: Some(9090), retries: None }.upgrade().unwrap();
//! assert_eq!(config.host, "localhost");
//! assert_eq!(config.port, 9090);
//! assert_eq!(config.retries, 3); // The field's own default wins.
//! ```
//!
//! If a function needs bounds that the struct does not have, write them in a `where` clause in
//! front of the function, inside the parentheses. Only upgrading then requires these bounds,
//! just as only upgrading requires `Default` for a bare `default`:
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//!
//! trait Limit {
//!     const MAX: Self;
//! }
//!
//! impl Limit for u8 {
//!     const MAX: Self = 100;
//! }
//!
//! #[optionized]
//! struct Config<Value> {
//!     #[optionize(default(where Value: Limit |_| Value::MAX))]
//!     limit: Value,
//! }
//!
//! assert_eq!(ConfigOptional::<u8> { limit: None }.upgrade().unwrap().limit, 100);
//! ```
//!
//! `default` cannot be combined with `flatten`, because flattened fields are
//! always supplied, nor with `partial`, because only upgrading fills missing
//! fields. Standard defaults add `FieldType: Default`, or
//! `Subject: Default` on the struct, only to the upgrade implementation; other
//! operations remain available without that bound.
//! Defaults cannot fail, but may panic. Functions should not invalidate
//! nested objects through shared interior state: nested values are checked again
//! when consumed, and a child that fails then is reported as an error of its field.
//!
//! ## Names and inherited attributes
//!
//! `name = "{}Patch"` changes the generated type name; `{}` expands to the subject's
//! name. On a named field, `{}` expands to that field's name. Tuple fields cannot
//! be renamed. Attributes after `#[optionized]` are inherited by default.
//!
//! `attrs(...)` specifies attributes on the generated type or field. With ordinary
//! attributes only, it replaces the inherited attributes; `attrs()` clears them.
//! Repeated lists are combined, so an empty list does not reset other lists.
//! The original subject's attributes remain in place.
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! #[optionize(name = "{}Patch", attrs(derive(Debug, Default)), attrs(), attrs(derive(Clone)))]
//! #[derive(PartialEq)]
//! struct Config {
//!     /// The listening port on the complete configuration.
//!     #[optionize(name = "set_{}", attrs(doc = "An optional port update."))]
//!     port: u16,
//! }
//!
//! let mut patch = ConfigPatch::default();
//! assert_eq!(patch.set_port, None);
//! patch.set_port = Some(8080);
//! assert_eq!(patch.clone().upgrade().unwrap().port, 8080);
//! ```
//!
//! To reuse original attributes, include selectors alongside ordinary attributes:
//!
//! | Item | Meaning |
//! | --- | --- |
//! | `+path` | Inherit original attributes with this exact path. |
//! | `..` | Inherit all original attributes. |
//! | `-path` | Exclude matching attributes from the inherited selection. |
//! | Ordinary attribute | Append this attribute after the inherited selection. |
//!
//! Selectors operate only on the original attributes: `-derive` does not remove
//! an explicitly added `derive(...)`. Inherited attributes keep their original
//! order; repeated selectors do not copy the same attribute twice, while multiple
//! original `doc` attributes are all preserved. Explicit attributes follow in
//! their written order across all lists and are not merged or deduplicated.
//! Paths match exactly, without name resolution; a selector that matches nothing
//! has no effect. `-path` alone does not imply inheriting everything else.
//! For a struct generated by `prost`, `attrs(.., -prost)` drops the `#[prost(...)]`
//! attributes and keeps the others.
//!
//! Generated implementations allow deprecated items when the mapping can use
//! them: when the struct or one of its fields is marked `#[deprecated]` or allows
//! or expects the `deprecated` lint, including through `attrs`, and always with
//! `object = ...` or `subject = ...`, whose external fields the macro cannot see.
//! Other mappings compile inside `forbid(deprecated)`, which rejects any
//! `allow(deprecated)`. Direct accesses in user code still follow the user's lint
//! settings, and deprecation attributes are inherited normally.
//!
//! The lint levels of a struct or a field, such as `#[allow(clippy::cast_lossless)]`,
//! also apply to the functions in its options.
//!
//! A lint that occurs in the subject need not occur in the object, where a field can have
//! another name or type. So the object gets an `#[allow(...)]` for each `#[expect(...)]`
//! that it inherits. The subject keeps its `#[expect(...)]`, and an `expect(...)` in
//! `attrs(...)` stays as well.
//!
//! This example retains the type's documentation while replacing its entire
//! derive list, and retains the field's documentation while appending another line:
//!
//! ```rust
//! use optionize::optionized;
//!
//! #[optionized]
//! /// Connection settings.
//! #[derive(Clone)]
//! #[optionize(attrs(.., -derive, derive(Debug, Default)))]
//! struct Config {
//!     /// The listening port.
//!     #[optionize(attrs(+doc, doc = "Omit to keep the current port."))]
//!     port: u16,
//! }
//!
//! let patch = ConfigOptional::default();
//! assert_eq!(format!("{patch:?}"), "ConfigOptional { port: None }");
//! let config = Config { port: 8080 };
//! assert_eq!(config.clone().port, 8080);
//! ```
//!
//! Each selector accepts an attribute path only. `+derive` or `-derive` selects
//! or excludes whole `derive(...)` attributes; selecting individual derived
//! traits is not supported. Replace the whole list as above instead:
//!
//! ```compile_fail
//! use optionize::optionized;
//! #[optionized]
//! #[derive(Debug, Clone)]
//! #[optionize(attrs(.., -derive(Clone)))]
//! struct Config { port: u16 }
//! ```
//!
//! ### Attributes for every wrapped field
//!
//! `wrapped(attrs(...))` on the struct applies the same rules to each field that the
//! object wraps in `Option`. A field's own `attrs` then selects from the result, so
//! it needs `..` to keep these attributes. Flattened fields are left alone.
//!
//! Serde formats need such attributes to tell an omitted update from a clear. By
//! default, Serde reads an absent field and `null` alike as `None`, and writes an
//! omitted update as `null`:
//!
//! ```rust
//! use optionize::optionized;
//! use serde::{Deserialize, Deserializer, Serialize};
//!
//! /// Reads a field that is present, so `null` becomes `Some(None)`.
//! fn supplied<'de, D: Deserializer<'de>, Value: Deserialize<'de>>(
//!     value: D,
//! ) -> Result<Option<Value>, D::Error> {
//!     Value::deserialize(value).map(Some)
//! }
//!
//! #[optionized]
//! #[optionize(wrapped(attrs(.., serde(
//!     default, // An absent field is `None`.
//!     deserialize_with = "supplied",
//!     skip_serializing_if = "Option::is_none",
//! ))))]
//! #[derive(Serialize, Deserialize)]
//! struct Config { host: String, label: Option<String> }
//!
//! let patch = serde_json::from_str::<ConfigOptional>(r#"{"label":null}"#).unwrap();
//! assert_eq!(patch.host, None); // Leave the host.
//! assert_eq!(patch.label, Some(None)); // Clear the label.
//! assert_eq!(serde_json::to_string(&patch).unwrap(), r#"{"label":null}"#);
//! // The host cannot be cleared, so `null` is an error.
//! assert!(serde_json::from_str::<ConfigOptional>(r#"{"host":null}"#).is_err());
//! ```
//!
//! Attributes written for the subject's own type, such as `#[serde(with = "...")]`,
//! do not fit the wrapped field. Drop them with `attrs(.., -serde, serde(...))`.
//!
//! ### Derives that already ran
//!
//! Place derives **after** `#[optionized]` if the object should inherit them.
//! A derive that has already run before the macro is not inherited:
//!
//! ```compile_fail,E0277
//! use optionize::optionized;
//! #[derive(Clone)]
//! #[optionized]
//! struct Config { port: u16 }
//! fn needs_clone<Value: Clone>() {}
//! needs_clone::<ConfigOptional>();
//! ```
//!
//! ## Skipped fields and partial structs
//!
//! `skip` removes a field from the object and leaves that subject field untouched
//! when patching. During upgrading, the field uses its own `default`, as in
//! `#[optionize(skip, default = value)]`, then the struct's `default`, then
//! `Default::default()`. It follows the same initialization rules as ordinary
//! upgrade defaults and can inspect the original object. `skip` can be combined
//! with `default`, but not other field options.
//!
//! ```rust
//! use optionize::{optionized, Load, Upgrade};
//!
//! #[optionized]
//! struct Config {
//!     port: u16,
//!     #[optionize(skip)]
//!     connections: Vec<u32>,
//!     #[optionize(skip, default = 3)]
//!     retries: u8,
//! }
//!
//! let mut config = ConfigOptional { port: Some(8080) }.upgrade().unwrap();
//! assert!(config.connections.is_empty());
//! assert_eq!(config.retries, 3);
//!
//! config.connections.push(7);
//! config.load(ConfigOptional { port: Some(9090) });
//! assert_eq!(config.port, 9090);
//! assert_eq!(config.connections, [7]); // Not part of the object.
//! ```
//!
//! By default, objects implement [`Merge`], [`Retain`], [`TryPatch`], [`Upgrade`],
//! and, when patching cannot fail, [`Patch`]. `partial` leaves out [`Upgrade`],
//! for objects that only update existing subjects. Their skipped fields then need
//! no default:
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade};
//!
//! struct Connection(u32);
//! #[optionized]
//! #[optionize(partial)]
//! struct Config {
//!     port: u16,
//!     #[optionize(skip)]
//!     connection: Connection,
//! }
//!
//! let mut config = Config { port: 8080, connection: Connection(7) };
//! config.load(ConfigOptional { port: Some(9090) });
//! assert_eq!(config.port, 9090);
//! assert_eq!(config.connection.0, 7);
//! ```
//!
//! Such an object cannot be upgraded:
//!
//! ```compile_fail
//! use optionize::{optionized, Upgrade};
//! #[optionized]
//! #[optionize(partial)]
//! struct Config { port: u16 }
//! ConfigOptional { port: Some(8080) }.upgrade();
//! ```
//!
//! ## Generics, markers, tuples, and units
//!
//! Field `cfg` and `cfg_attr` conditions are evaluated before mapping fields,
//! including attributes enabled by `cfg_attr`. Removed fields need no available
//! type and do not contribute validation or equality bounds. Tuple indices are
//! determined after conditional fields are removed.
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//! #[optionized]
//! struct Config {
//!     #[cfg(any())]
//!     platform: UnavailableType,
//!     #[cfg_attr(all(), optionize(name = "active"))]
//!     enabled: bool,
//! }
//! let config = ConfigOptional { active: Some(true) }.upgrade().unwrap();
//! assert!(config.enabled);
//! ```
//!
//! Generated objects preserve the subject's generic parameters and bounds,
//! including lifetimes and const parameters. Borrows may refer to local values:
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! struct Window<'v, Value, const SIZE: usize> {
//!     values: &'v [Value; SIZE],
//! }
//! let values = [1, 2, 3];
//! let patch = WindowOptional { values: Some(&values) };
//! assert_eq!(patch.upgrade().unwrap().values, &values);
//! ```
//!
//! If skipping fields leaves a type or lifetime parameter unused, add
//! `marked` to inject a `PhantomData` field. Named structs use an available
//! `_marker` name by default; `marked(name = ...)` chooses one explicitly.
//! `marked(attrs(...))` uses the same attribute-selection rules, starting from
//! the marker's default `#[doc(hidden)]` attribute. For example,
//! `marked(attrs(.., allow(dead_code)))` keeps it and adds another attribute.
//!
//! ```rust
//! use core::marker::PhantomData;
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! #[optionize(marked(name = data, attrs(doc = "Tracks the data type.")))]
//! struct Config<Data: Default> {
//!     port: u16,
//!     #[optionize(skip)]
//!     cache: Data,
//! }
//!
//! let patch = ConfigOptional::<Vec<u8>> { port: Some(8080), data: PhantomData };
//! assert!(patch.upgrade().unwrap().cache.is_empty());
//! ```
//!
//! Tuple fields keep their order, with skipped fields removed. A marker is appended
//! to a tuple object and cannot be given a name. Unit subjects produce unit objects
//! unless marked: then the object has a tuple marker, or a named marker when
//! `marked(name = ...)` is specified.
//!
//! ```rust
//! use core::marker::PhantomData;
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! struct Address(String, u16);
//! #[optionized]
//! struct Empty;
//! #[optionized]
//! #[optionize(marked)]
//! struct Tagged;
//!
//! let address = AddressOptional(Some("localhost".into()), Some(8080)).upgrade().unwrap();
//! assert_eq!((address.0.as_str(), address.1), ("localhost", 8080));
//! let _ = EmptyOptional.upgrade::<Empty>().unwrap();
//! let _ = TaggedOptional(PhantomData).upgrade::<Tagged>().unwrap();
//! ```
//!
//! ## Flattened fields
//!
//! `flatten` omits the extra `Option` wrapper. Such fields always participate in
//! patching and merging, including when their own value is `None`. They cannot
//! represent an omitted update and do not need a presence check during upgrading.
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Merge};
//!
//! #[optionized]
//! struct Config {
//!     #[optionize(flatten)]
//!     socket_mark: Option<u32>,
//!     port: u16,
//! }
//! let mut config = Config { socket_mark: Some(7), port: 8080 };
//! let mut patch = ConfigOptional { socket_mark: Some(9), port: None };
//! patch.merge(ConfigOptional { socket_mark: None, port: None });
//! config.load(patch);
//! assert_eq!(config.socket_mark, None);
//! assert_eq!(config.port, 8080);
//! ```
//!
//! ## Nested patches
//!
//! `nest` delegates operations to the nested object's traits; patching stages the
//! child through [`TryPatch`]. Without `nest`, a supplied child replaces the whole
//! child. With `nest`, merging and patching preserve omitted child fields. `flatten`
//! and `nest` can be combined: the child patch is always present, but it still
//! applies its own partial-update rules.
//!
//! The nested object is the one that `#[optionized]` generates for the child, whatever its
//! name is and wherever it is. Any other object has to be named, as in
//! `nest = EndpointPatch` or `nest = "EndpointPatch"`, even if the child itself has
//! `object = EndpointPatch`.
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Merge, Retain};
//!
//! #[optionized]
//! struct Endpoint { host: String, port: u16 }
//! #[optionized]
//! struct Config {
//!     #[optionize(nest)]
//!     primary: Endpoint,
//!     #[optionize(flatten, nest)]
//!     fallback: Endpoint,
//! }
//!
//! let mut config = Config {
//!     primary: Endpoint { host: "primary".into(), port: 8080 },
//!     fallback: Endpoint { host: "fallback".into(), port: 8081 },
//! };
//! let mut patch = ConfigOptional {
//!     primary: Some(EndpointOptional { host: Some("gateway".into()), port: None }),
//!     fallback: EndpointOptional { host: None, port: Some(9091) },
//! };
//! patch.merge(ConfigOptional {
//!     primary: Some(EndpointOptional { host: None, port: Some(9090) }),
//!     fallback: EndpointOptional { host: None, port: None },
//! });
//! config.load(patch);
//! assert_eq!(config.primary.host, "gateway");
//! assert_eq!(config.primary.port, 9090);
//! assert_eq!(config.fallback.host, "fallback");
//! assert_eq!(config.fallback.port, 9091);
//!
//! // Comparison also recurses; Endpoint itself does not need PartialEq.
//! let mut patch = ConfigOptional {
//!     primary: Some(EndpointOptional { host: None, port: Some(9090) }),
//!     fallback: EndpointOptional { host: None, port: Some(9091) },
//! };
//! assert!(!patch.retain(&config));
//! assert!(patch.primary.is_none());
//! assert!(patch.fallback.port.is_none());
//! ```
//!
//! Upgrading validates every supplied child recursively. An omitted child is a
//! missing field; a flattened child is always validated. In a partial baseline, an
//! omitted child is unknown, so even an explicitly supplied empty child patch is
//! retained when compared with it.
//!
//! ### Optional children
//!
//! A field of type `Option<Child>` nests as well. Its update can leave, clear, patch,
//! or create the child:
//!
//! | Patch value | The subject has a child | The subject has none |
//! | --- | --- | --- |
//! | `None` | Leave it unchanged | Leave it absent |
//! | `Some(None)` | Remove it | Leave it absent |
//! | `Some(Some(patch))` | Patch it | Create it by upgrading `patch` |
//!
//! Creating a child fails when its patch is incomplete. The parent therefore
//! implements [`TryPatch`] but not [`Patch`], and the nested object needs [`Upgrade`],
//! whose errors convert into those of its [`TryPatch`]. A failure leaves the whole
//! subject unchanged.
//!
//! ```rust
//! use optionize::{optionized, TryLoad};
//!
//! #[optionized]
//! struct Tls { cert: String, port: u16 }
//! #[optionized]
//! struct Config {
//!     #[optionize(nest)]
//!     tls: Option<Tls>,
//! }
//!
//! let port = |port| ConfigOptional {
//!     tls: Some(Some(TlsOptional { cert: None, port: Some(port) })),
//! };
//! let mut config = Config { tls: None };
//! assert!(config.try_load(port(443)).is_err()); // Nothing supplies the certificate.
//!
//! config.try_load(ConfigOptional {
//!     tls: Some(Some(TlsOptional { cert: Some("node.pem".into()), port: Some(443) })),
//! }).unwrap();
//! config.try_load(port(8443)).unwrap();
//! let tls = config.tls.as_ref().unwrap();
//! assert_eq!((tls.cert.as_str(), tls.port), ("node.pem", 8443));
//!
//! config.try_load(ConfigOptional { tls: Some(None) }).unwrap();
//! assert!(config.tls.is_none());
//! ```
//!
//! An object cannot say "clear, then patch", so merging a child's patch into an
//! earlier clear keeps only the patch. A child that exists is then patched instead of
//! replaced.
//!
//! ### Recursive structs
//!
//! A struct cannot nest itself, whether directly or through other structs, since each of its
//! implementations would then require itself. Without `nest`, a field such as
//! `next: Option<Box<Node>>` is updated as a whole.
//!
//! ## Converted fields
//!
//! `as = Type` maps a field to a different type in the generated object, such as a
//! plain representation of a subject-only type. Downgrading converts the subject's
//! value into the object's type, while patching and upgrading convert it back. Both
//! directions use `From` unless `with` supplies a function for them; the conversion
//! back may also fail, as described in [Fallible conversions](#fallible-conversions).
//!
//! `with(from = ..., into = ...)` takes these functions relative to the annotated
//! field: `from` converts the `as` type into the field's type, and `into` converts the
//! field's type into the `as` type, like `From` and `Into` on the field's type. Each is
//! any expression that coerces to such a `fn`, so mapping a foreign type to another
//! foreign type needs no wrapper; an omitted direction still uses `From`. Under
//! `subject = ...`, the annotated field belongs to the object, so `from` serves
//! downgrading and `into` serves patching and upgrading. Like the function of a
//! [default](#upgrade-defaults), each can have a `where` clause, as in
//! `with(into(where Value: Display |value| value.to_string()))`, which only restricts the
//! operations that call it.
//!
//! The object's type may be any type, such as a tuple or an array. Attribute values
//! are parsed as expressions, so generic arguments use `::<...>`, and a type that is
//! not also an expression is quoted, as in `as = "&'static str"`. As everywhere in the
//! struct and its options, `Self` is the annotated struct.
//!
//! A converted field combines with `flatten` and with `default`, but not with
//! `nest`, which already determines the object's field type. Under `subject = ...`,
//! `as` names the subject's field type, following `nest`.
//!
//! ```rust
//! use core::time::Duration;
//! use optionize::{optionized, Load, Downgrade, Upgrade, Retain};
//!
//! /// The object representation of a duration.
//! #[derive(Debug, PartialEq)]
//! struct Seconds(u64);
//!
//! impl From<Duration> for Seconds {
//!     fn from(value: Duration) -> Self {
//!         Self(value.as_secs())
//!     }
//! }
//!
//! impl From<Seconds> for Duration {
//!     fn from(value: Seconds) -> Self {
//!         Self::from_secs(value.0)
//!     }
//! }
//!
//! #[optionized]
//! struct Config {
//!     #[optionize(as = Seconds)]
//!     timeout: Duration,
//! }
//!
//! let patch = Config { timeout: Duration::from_secs(30) }.downgrade::<ConfigOptional>();
//! assert_eq!(patch.timeout, Some(Seconds(30)));
//!
//! let mut config = Config { timeout: Duration::ZERO };
//! config.load(ConfigOptional { timeout: Some(Seconds(7)) });
//! assert_eq!(config.timeout, Duration::from_secs(7));
//! assert_eq!(
//!     ConfigOptional { timeout: Some(Seconds(9)) }.upgrade().unwrap().timeout,
//!     Duration::from_secs(9)
//! );
//!
//! // Nothing says how to compare the two types, so the update is kept.
//! let mut patch = ConfigOptional { timeout: Some(Seconds(7)) };
//! assert!(patch.retain(&config));
//! assert_eq!(patch.timeout, Some(Seconds(7)));
//! ```
//!
//! With `with`, the same mapping needs no wrapper type:
//!
//! ```rust
//! use core::time::Duration;
//! use optionize::{optionized, Load, Downgrade, Upgrade};
//!
//! #[optionized]
//! struct Config {
//!     #[optionize(as = u64, with(from = Duration::from_secs, into = |timeout| timeout.as_secs()))]
//!     timeout: Duration,
//! }
//!
//! let patch = Config { timeout: Duration::from_secs(30) }.downgrade::<ConfigOptional>();
//! assert_eq!(patch.timeout, Some(30));
//! assert_eq!(patch.upgrade().unwrap().timeout, Duration::from_secs(30));
//! ```
//!
//! Without any function, `as` needs `From` in both directions, and a missing one is an
//! error at the field. When `with` only supplies the conversion into the subject, the
//! one back is optional, since only downgrading uses it: without it, the subject lacks
//! [`Downgrade`], and so does every subject nesting it, while all other operations
//! remain. Input that is parsed but never written back thus needs a single function:
//!
//! ```rust
//! use core::time::Duration;
//! use optionize::{optionized, Upgrade};
//!
//! #[optionized]
//! struct Config {
//!     #[optionize(as = u64, with(from = Duration::from_secs))]
//!     timeout: Duration,
//! }
//!
//! let config = ConfigOptional { timeout: Some(30) }.upgrade().unwrap();
//! assert_eq!(config.timeout, Duration::from_secs(30));
//! ```
//!
//! ```compile_fail,E0599
//! # use core::time::Duration;
//! # use optionize::{optionized, Downgrade};
//! # #[optionized]
//! # struct Config {
//! #     #[optionize(as = u64, with(from = Duration::from_secs))]
//! #     timeout: Duration,
//! # }
//! let _ = Config { timeout: Duration::ZERO }.downgrade(); // `u64: From<Duration>` does not exist.
//! ```
//!
//! ### Comparing converted fields
//!
//! The two sides of a converted field have different types, so [`Retain::retain`]
//! cannot tell whether an update is redundant and keeps it. `with(eq = function)`
//! compares them: the function takes a reference to a value of the field and one to a value
//! of the `as` type, like [`PartialEq::eq`] of the field's type, and returns whether they
//! are equal. When the baseline is another object,
//! the two object values are compared with `PartialEq` instead; if their type lacks it,
//! the patch can still be compared with the subject.
//!
//! ```rust
//! use core::time::Duration;
//! use optionize::{optionized, Downgrade, Retain};
//!
//! #[optionized]
//! #[derive(Clone)]
//! struct Config {
//!     name: String,
//!     #[optionize(as = u64, with(
//!         from = Duration::from_secs,
//!         into = |timeout| timeout.as_secs(),
//!         eq = |timeout, seconds| timeout.as_secs() == *seconds,
//!     ))]
//!     timeout: Duration,
//! }
//!
//! let current = Config { name: "node".into(), timeout: Duration::from_secs(30) };
//! let mut patch = current.clone().downgrade::<ConfigOptional>();
//! assert!(!patch.retain(&current)); // Nothing changes.
//!
//! let mut patch = ConfigOptional { name: Some("node".into()), timeout: Some(60) };
//! assert!(patch.retain(&current));
//! assert_eq!((patch.name, patch.timeout), (None, Some(60)));
//! ```
//!
//! ### Fallible conversions
//!
//! `with(try_from = function)` converts the object's value into the subject's and
//! may fail: the function takes the value and returns `Result<Field, E>`, where
//! `E: Into<Box<dyn Error + Send + Sync + 'static>>`, so an error type that is not
//! itself `Error`, such as `anyhow::Error`, works too. A bare `with(try_from)` uses
//! `TryFrom`.
//! Under `subject = ...`, the same option is spelled `try_into`. Only this direction
//! may fail; downgrading still uses `into` or `From`.
//!
//! [`Upgrade::validate`] checks completeness only and never converts. `upgrade()`
//! runs every conversion before returning and reports each failure as an
//! [`ErrorKind::Convert`] of its field. A missing field with a `default` is not converted.
//! Since `upgrade()` consumes the patch, use a [borrowed object](#borrowed-objects) if
//! the raw values must survive a failed conversion.
//!
//! An object with a fallible conversion implements [`TryPatch`] but not [`Patch`], so
//! it is applied with `try_patch` or `try_load`. Staging converts every field before
//! any is written, so a failed patch leaves the subject unchanged.
//!
//! ```rust
//! use core::net::SocketAddr;
//! use optionize::{optionized, ErrorKind, TryLoad, Downgrade, Upgrade};
//!
//! #[optionized]
//! #[derive(Debug)]
//! struct Config {
//!     name: String,
//!     #[optionize(as = String, with(
//!         try_from = |raw: String| raw.parse::<SocketAddr>(),
//!         into = |listen| listen.to_string(),
//!     ))]
//!     listen: SocketAddr,
//! }
//!
//! let patch = ConfigOptional { name: Some("node".into()), listen: Some("nowhere".into()) };
//! patch.validate().unwrap(); // Complete, although `listen` does not parse.
//! let errors = patch.upgrade().unwrap_err();
//! assert!(matches!(errors[0].kind, ErrorKind::Convert(_)));
//!
//! let mut config = Config { name: "node".into(), listen: "127.0.0.1:80".parse().unwrap() };
//! let rejected = ConfigOptional { name: Some("edge".into()), listen: Some("nowhere".into()) };
//! assert!(config.try_load(rejected).is_err());
//! assert_eq!(config.name, "node"); // Nothing was applied.
//!
//! config.try_load(ConfigOptional { name: None, listen: Some("10.0.0.1:8080".into()) }).unwrap();
//! assert_eq!(config.listen.port(), 8080);
//! ```
//!
//! A fallible object cannot be loaded infallibly:
//!
//! ```compile_fail,E0599
//! use optionize::{optionized, Load, Downgrade};
//! #[optionized]
//! struct Config {
//!     #[optionize(as = i64, with(try_from, into = i64::from))]
//!     small: u8,
//! }
//! let mut config = Config { small: 1 };
//! config.load(ConfigOptional { small: Some(2) });
//! ```
//!
//! Whether a parent implements [`Patch`] follows from its fields: it does if it has no fallible
//! conversion of its own, and if every nested object implements [`Patch`]. Otherwise, only
//! `try_patch` and `try_load` are available, and the errors of a nested object are reported as
//! [`ErrorKind::Nested`] of its field. The subject is only changed after all objects in the tree
//! have been staged successfully.
//!
//! ```compile_fail,E0599
//! use optionize::{optionized, Load, Downgrade};
//! #[optionized]
//! struct Child {
//!     #[optionize(as = i64, with(try_from, into = i64::from))]
//!     small: u8,
//! }
//! #[optionized]
//! struct Parent {
//!     #[optionize(nest)]
//!     child: Child,
//! }
//! let mut parent = Parent { child: Child { small: 1 } };
//! parent.load(ParentOptional { child: None }); // The child can fail.
//! ```
//!
//! ```rust
//! use optionize::{optionized, TryLoad, Downgrade};
//! #[optionized]
//! struct Child {
//!     #[optionize(as = i64, with(try_from, into = i64::from))]
//!     small: u8,
//! }
//! #[optionized]
//! struct Parent {
//!     label: String,
//!     #[optionize(nest)]
//!     child: Child,
//! }
//!
//! let mut parent = Parent { label: "a".into(), child: Child { small: 1 } };
//! let rejected = ParentOptional {
//!     label: Some("b".into()),
//!     child: Some(ChildOptional { small: Some(300) }),
//! };
//! assert!(parent.try_load(rejected).is_err());
//! assert_eq!((parent.label.as_str(), parent.child.small), ("a", 1));
//! ```
//!
//! ## Existing objects and external subjects
//!
//! At least one side of a mapping must be local to the crate defining it.
//! The external side needs public accessible fields and no optionize annotations.
//! This supports generated protobuf structs in either direction. The modules below
//! stand in for types that can instead be imported from another crate.
//!
//! ### Using an existing object
//!
//! `object = ...` generates trait implementations for an existing object instead
//! of generating another struct. Its fields must match the mapping's types, names,
//! `flatten`, `skip`, and `nest` choices. It cannot be combined with struct-level
//! `name`, `attrs`, `wrapped`, `subject`, or `marked`, nor with `attrs` on a field.
//!
//! `object` and `subject` both accept an unquoted type path or a string template.
//! In strings, `{}` is replaced with the annotated struct's name. Generic arguments
//! must be explicit: unquoted paths use `::<Value>` because attribute values are
//! parsed as expressions; strings may use `<Value>`.
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Upgrade};
//! mod wire {
//!     pub struct ConfigPatch<Value> { pub value: Option<Value> }
//! }
//!
//! // A reusable pattern also works when this attribute is applied by another macro.
//! #[optionized]
//! #[optionize(object = "wire::{}Patch<Value>")]
//! struct Config<Value> { value: Value }
//!
//! let patch = Config { value: "node".into() }.downgrade::<wire::ConfigPatch<String>>();
//! let config = patch.upgrade::<Config<String>>().unwrap();
//! assert_eq!(config.value, "node");
//! ```
//!
//! The direct path `object = wire::ConfigPatch::<Value>` selects the same type.
//! Lifetimes and const arguments must likewise be written in an existing type path;
//! only generated object types inherit those arguments automatically.
//! The field options `nest` and `as` accept the same syntax, and `{}` is the name of the
//! annotated struct there as well, as in `nest = "wire::{}Endpoint"`.
//!
//! ### Using an external subject
//!
//! Put the macro on the local object and specify `subject = ...`. The subject needs no
//! annotation, but its fields have to be visible to the object. Declare ordinary object
//! fields as `Option<Value>` yourself; type aliases for `Option` also work.
//! Flattened fields retain their declared types. In this direction, a field's `name`
//! selects the **subject** field, and `nest = Type` names the type of the field in the
//! **subject**. As in the other direction, `nest` needs no type if `#[optionized]` has
//! generated the nested object.
//!
//! ```rust
//! use optionize::{optionized, Load, Downgrade, Upgrade, Retain};
//! mod model {
//!     pub struct Endpoint { pub port: u16 }
//!     pub struct Config<Value> { pub enabled: bool, pub data: Value, pub endpoint: Endpoint }
//! }
//!
//! #[optionized]
//! #[optionize(subject = model::Endpoint)]
//! struct EndpointPatch { port: Option<u16> }
//!
//! #[optionized]
//! #[optionize(subject = model::Config::<Value>)]
//! struct ConfigPatch<Value> {
//!     #[optionize(name = "enabled")]
//!     active: Option<bool>,
//!     data: Option<Value>,
//!     #[optionize(nest = model::Endpoint)]
//!     endpoint: Option<EndpointPatch>,
//! }
//!
//! let mut config = model::Config {
//!     enabled: false,
//!     data: String::from("node"),
//!     endpoint: model::Endpoint { port: 8080 },
//! };
//! config.load(ConfigPatch { active: Some(true), data: None, endpoint: None });
//! assert!(config.enabled);
//! assert_eq!(config.endpoint.port, 8080);
//! let mut patch = ConfigPatch { active: Some(true), data: None, endpoint: None };
//! assert!(!patch.retain(&config));
//! let patch = config.downgrade::<ConfigPatch<String>>();
//! assert_eq!(patch.upgrade().unwrap().data, "node");
//! ```
//!
//! With `subject`, a `skip` field declares an unmanaged subject field using its
//! subject type; the macro removes it from the local object. The same `partial`
//! and upgrade-default rules apply. `subject` cannot be combined with `object` or
//! struct-level `name`. The implementations are the same: the object gets [`Merge`],
//! [`TryPatch`], [`Patch`], [`Upgrade`], [`Retain`], and [`Baseline`], and the subject gets
//! [`TryLoad`], [`Load`], [`Downgrade`], and [`Baseline`].
//!
//! ## Borrowed objects
//!
//! `upgrade()` and `try_patch()` consume the object, so a failed conversion loses the
//! raw data. A **borrowed object** implements [`Upgrade`], [`TryPatch`], and
//! [`Patch`] for `&Object` instead of `Object`: nothing is moved out, the caller keeps
//! the raw value to correct and retry, and the subject may borrow from it. The owned
//! struct keeps [`Merge`], [`Retain`], and [`Baseline`], and subjects still `downgrade()`
//! into it.
//!
//! Write a `&` before the generated name, as in `name = "&{}Raw"`, or before an
//! existing object, as in `object = &wire::Config`. `&mut` is rejected. Then call the
//! operations on a reference, or pass one to `load` and `try_load`:
//!
//! ```rust
//! use optionize::{optionized, TryLoad, Downgrade, Upgrade};
//!
//! #[optionized]
//! #[optionize(name = "&{}Raw")]
//! #[derive(Debug, PartialEq)]
//! struct Config {
//!     name: String,
//!     #[optionize(as = String, with(
//!         try_from = |raw: &String| raw.parse::<u16>(),
//!         into = |port| port.to_string(),
//!     ))]
//!     port: u16,
//! }
//!
//! let mut raw = ConfigRaw { name: Some("node".into()), port: Some("http".into()) };
//! assert!((&raw).upgrade().is_err());
//! raw.port = Some("80".into()); // The raw value survived the failure.
//! let config = (&raw).upgrade().unwrap();
//! assert_eq!(config, Config { name: "node".into(), port: 80 });
//!
//! let mut other = Config { name: "other".into(), port: 1 };
//! other.try_load(&raw).unwrap(); // The same raw value patches any number of subjects.
//! assert_eq!(other, config);
//! ```
//!
//! Since the raw value cannot be moved out of a borrow:
//!
//! - A plain field is cloned, which requires `Clone` of its type. Only the three
//!   borrowed implementations require it; the owned operations do not.
//! - A conversion function receives `&'o Raw` instead of `Raw`, as in
//!   `with(from = String::as_str)` or `try_from = |raw: &String| ..`, and its result may
//!   borrow from the object. A conversion without a function is cloned first and then
//!   converted with `From<Raw>` or `TryFrom<Raw>`, which requires `Raw: Clone`.
//! - A nested object is reached through its own borrowed implementation, so it must
//!   be a borrowed object too: a nested `ChildRaw` requires `&ChildRaw: Upgrade<Child>`,
//!   `TryPatch<Child>`, and, for the parent's `Patch`, `Patch<Child>`.
//! - `default(function)` keeps the signature `fn(&Object) -> Value`, taking the owned
//!   struct, not a reference to the reference.
//! - The subject implements `TryLoad<&Object>`. If you implement [`TryPatch`] for the owned
//!   object yourself, add `impl TryLoad<Object> for Subject {}` to load it by value.
//!
//! ```compile_fail,E0277
//! use optionize::optionized;
//! struct Token; // Deliberately has no Clone implementation.
//! #[optionized]
//! #[optionize(name = "&{}Raw")]
//! struct Config { token: Token }
//! let raw = ConfigRaw { token: Some(Token) };
//! let _ = (&raw).upgrade::<Config>();
//! ```
//!
//! A lifetime after the `&` names the borrow, as in `name = "&'a {}Raw"`; a lifetime
//! needs the quoted form for `object`, since `&'o path` is not an expression. A
//! lifetime that is a parameter of the struct is used as it is, which lets the subject
//! borrow from the object. Otherwise, or when it is elided, the implementations declare
//! an extra lifetime parameter.
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//! mod wire {
//!     pub struct Config { pub name: Option<String> }
//! }
//!
//! #[optionized]
//! #[optionize(object = "&'o wire::Config")]
//! struct Config<'o> {
//!     #[optionize(as = String, with(from = String::as_str, into = |name| name.to_owned()))]
//!     name: &'o str,
//! }
//!
//! let raw = wire::Config { name: Some("node".into()) };
//! let config = (&raw).upgrade().unwrap(); // Borrows `raw`.
//! assert_eq!(config.name, "node");
//! ```
//!
//! ## Retaining changes
//!
//! [`Retain::retain`] removes updates already represented by a complete or partial
//! baseline, borrowing values without requiring `Clone`. It returns `true` when
//! updates remain, or `false` when the entire patch can be omitted relative to that
//! baseline. Unknown baseline fields do not remove updates.
//!
//! ```rust
//! use optionize::{optionized, Retain};
//!
//! #[optionized]
//! struct Config { enabled: bool, socket_mark: Option<u32> }
//!
//! let current = Config { enabled: true, socket_mark: Some(7) };
//! let mut patch = ConfigOptional { enabled: Some(true), socket_mark: Some(None) };
//! assert!(patch.retain(&current));
//! assert_eq!(patch.enabled, None);
//! assert_eq!(patch.socket_mark, Some(None)); // Still needs to clear the current value.
//!
//! let unknown = ConfigOptional { enabled: None, socket_mark: None };
//! assert!(patch.retain(&unknown));
//! assert_eq!(patch.socket_mark, Some(None)); // Unknown does not mean already cleared.
//!
//! let cleared = ConfigOptional { enabled: None, socket_mark: Some(None) };
//! assert!(!patch.retain(&cleared));
//! assert_eq!(patch.socket_mark, None);
//! ```
//!
//! `retain` works when the compared fields implement `PartialEq`. The subject itself need
//! not implement `PartialEq`. Nested patches compare their fields recursively, and
//! skipped fields do not participate. Converted fields only do
//! [with a function to compare them](#comparing-converted-fields).
//! Equality follows each field's `PartialEq` implementation; for example, a floating
//! point `NaN` compares unequal to itself and remains in the patch.
//!
//! Flattened fields stay stored because they cannot represent absence. Their
//! equality still affects the return value: **`false` does not imply that every
//! stored field is `None`**.
//!
//! ```rust
//! use optionize::{optionized, Retain};
//! #[optionized]
//! struct Config {
//!     #[optionize(flatten)]
//!     enabled: bool,
//! }
//! let mut patch = ConfigOptional { enabled: false };
//! assert!(!patch.retain(&Config { enabled: false }));
//! assert!(!patch.enabled); // The flattened value is still present.
//! assert!(patch.retain(&Config { enabled: true }));
//! ```
//!
//! A generic function can accept both a complete subject and another patch as the baseline with
//! the bound `Baseline<Subject, Patch::Object>`, which the macro implements for both. The bound
//! has to name the object, because a subject can have several objects and is a baseline of each
//! of them separately. A call infers it:
//!
//! ```rust
//! use optionize::{optionized, Baseline, Retain};
//!
//! fn retain_changes<Patch, Subject, Current>(patch: &mut Patch, baseline: &Current) -> bool
//! where
//!     Patch: Retain<Subject>,
//!     Current: Baseline<Subject, Patch::Object>,
//! {
//!     patch.retain(baseline)
//! }
//!
//! #[derive(PartialEq)]
//! struct Token(String); // Deliberately has no Clone implementation.
//! #[optionized]
//! struct Config { token: Token }
//!
//! let current = Config { token: Token("same".into()) };
//! let mut patch = ConfigOptional { token: Some(Token("same".into())) };
//! assert!(!retain_changes(&mut patch, &current));
//! let mut patch = ConfigOptional { token: Some(Token("new".into())) };
//! assert!(retain_changes(&mut patch, &ConfigOptional { token: None }));
//! assert_eq!(patch.token.unwrap().0, "new");
//! ```
//!
//! The bound [`Comparable`] covers both cases at once: a patch can be compared with another
//! patch of the same type, and with the complete subject:
//!
//! ```rust
//! use optionize::{optionized, Comparable};
//!
//! /// Whether anything remains to be sent.
//! fn is_news<Subject, Patch>(patch: &mut Patch, sent: &Patch, current: &Subject) -> bool
//! where
//!     Subject: Comparable<Patch>,
//! {
//!     patch.retain(sent) && patch.retain(current)
//! }
//!
//! #[optionized]
//! struct Config { port: u16 }
//!
//! let (sent, current) = (ConfigOptional { port: Some(80) }, Config { port: 81 });
//! assert!(!is_news(&mut ConfigOptional { port: Some(80) }, &sent, &current));
//! assert!(!is_news(&mut ConfigOptional { port: Some(81) }, &sent, &current));
//! assert!(is_news(&mut ConfigOptional { port: Some(82) }, &sent, &current));
//! ```
//!
//! You can use any other type as a baseline if you implement [`Baseline`] for it.
//! [`Baseline::trim`] removes each update for which the type already has the same value, and
//! returns whether any update remains. [`Merge::is_empty`] checks this for all fields,
//! including those that the type does not know:
//!
//! ```rust
//! use optionize::{optionized, Baseline, Merge, Retain};
//!
//! #[optionized]
//! struct Config { enabled: bool, port: u16 }
//! struct Status { active: bool }
//!
//! impl Baseline<Config, ConfigOptional> for Status {
//!     fn trim(&self, patch: &mut ConfigOptional) -> bool {
//!         patch.enabled.take_if(|enabled| *enabled == self.active);
//!         !patch.is_empty()
//!     }
//! }
//!
//! let mut patch = ConfigOptional { enabled: Some(true), port: Some(8080) };
//! assert!(patch.retain(&Status { active: true }));
//! assert_eq!(patch.enabled, None);
//! assert_eq!(patch.port, Some(8080)); // Status knows nothing about the port.
//! ```
//!
//! For a nested object, use `patch.child.take_if(|child| !child.retain(&self.child))`.
//!
//! `is_empty` always returns `false` for an object with a flattened field that is not nested,
//! because such a field always holds a value. If your baseline knows this field, compare it in
//! `trim`, and return `true` only if its value differs or another field still holds an update.
//!
//! If you write a patch by hand, it can use the baselines of a generated object. Name that
//! object as [`Retain::Object`]. In `retain`, move the updates into such an object, call
//! `retain` on it, and take back what remains:
//!
//! ```rust
//! use optionize::{optionized, Baseline, Retain};
//!
//! #[optionized]
//! struct Config { enabled: bool, port: u16 }
//! struct PortOnly(Option<u16>);
//!
//! impl Retain<Config> for PortOnly {
//!     type Object = ConfigOptional;
//!
//!     fn retain(&mut self, baseline: &(impl Baseline<Config, ConfigOptional> + ?Sized)) -> bool {
//!         let mut patch = ConfigOptional { enabled: None, port: self.0.take() };
//!         patch.retain(baseline);
//!         self.0 = patch.port;
//!         self.0.is_some()
//!     }
//! }
//!
//! assert!(!PortOnly(Some(80)).retain(&Config { enabled: true, port: 80 }));
//! assert!(!PortOnly(Some(80)).retain(&ConfigOptional { enabled: None, port: Some(80) }));
//! ```
//!
//! A field that does not implement `PartialEq` only prevents comparisons. All other operations
//! still work:
//!
//! ```rust
//! use optionize::{optionized, Upgrade};
//! struct Connection;
//! #[optionized]
//! struct Config { connection: Connection }
//! let _ = ConfigOptional { connection: Some(Connection) }.upgrade::<Config>().unwrap();
//! ```
//!
//! But `retain` does not compile:
//!
//! ```compile_fail
//! use optionize::{optionized, Retain};
//! struct Connection;
//! #[optionized]
//! struct Config { connection: Connection }
//! let mut patch = ConfigOptional { connection: Some(Connection) };
//! patch.retain(&Config { connection: Connection });
//! ```
//!
//! The same applies to the fields of a nested object, even if a particular patch does not
//! contain this object:
//!
//! ```compile_fail
//! use optionize::{optionized, Retain};
//! struct Connection;
//! #[optionized]
//! struct Child { connection: Connection }
//! #[optionized]
//! struct Parent {
//!     #[optionize(nest)]
//!     child: Child,
//! }
//! let mut patch = ParentOptional { child: None };
//! patch.retain(&Parent { child: Child { connection: Connection } });
//! ```
//!
//! ## Validation and errors
//!
//! `validate()` borrows the patch and collects all missing fields and nested
//! validation failures in an [`ErrorCollection`]. `upgrade()` validates and then
//! consumes the patch **on success or failure**. Validate first when an invalid
//! patch must remain available for correction. `validate()` only checks completeness;
//! a nested child that still fails while `upgrade()` consumes it is reported as an
//! [`ErrorKind::Nested`] instead of a panic.
//!
//! ```rust
//! use optionize::{optionized, Error, ErrorKind, FieldInfo, Upgrade, Merge};
//!
//! #[optionized]
//! struct Endpoint { port: u16 }
//! #[optionized]
//! struct Config {
//!     #[optionize(name = "label")]
//!     name: String,
//!     note: Option<String>,
//!     #[optionize(nest)]
//!     endpoint: Endpoint,
//! }
//!
//! let mut patch = ConfigOptional {
//!     label: None,
//!     note: Some(None), // Explicitly cleared: this nullable field is complete.
//!     endpoint: Some(EndpointOptional { port: None }),
//! };
//! let errors = patch.validate().unwrap_err();
//! assert_eq!(errors.len(), 2);
//! assert!(errors.iter().any(|error| matches!(error, Error {
//!     field: FieldInfo { subject: "name", object: "label" },
//!     kind: ErrorKind::Missing,
//!     ..
//! })));
//! let nested = errors.iter().find(|error| matches!(error.kind, ErrorKind::Nested(_))).unwrap();
//! assert!(std::error::Error::source(nested).is_some());
//! // A path leads through nested errors to the field that failed.
//! let paths = errors.iter().map(|error| error.path().to_string()).collect::<Vec<_>>();
//! assert_eq!(paths, ["label", "endpoint.port"]);
//! // Display groups errors by mapping; iteration permits structured reporting.
//! assert!(errors.to_string().contains("Missing required field"));
//!
//! patch.merge(ConfigOptional {
//!     label: Some("node".into()),
//!     note: None,
//!     endpoint: Some(EndpointOptional { port: Some(8080) }),
//! });
//! let config = patch.upgrade().unwrap();
//! assert_eq!(config.name, "node");
//! assert_eq!(config.note, None);
//! assert_eq!(config.endpoint.port, 8080);
//! ```
//!
//! Each error identifies the subject/object mapping through [`TypeInfo`] and the
//! field through [`FieldInfo`], which has its names in the subject and in the object. Its
//! [`ErrorKind`] says why the field failed. A nested error wraps an individual child error accessible through
//! [`core::error::Error::source`]. [`Error::path`] follows these down to the field that
//! failed, and displays the names used in the patch, which suits messages about
//! configuration files.
//!
//! ## Crate paths
//!
//! Renamed Cargo dependencies are detected automatically. When using a re-export or
//! another custom path, provide it to **`optionized`**, not the `optionize` helper:
//!
//! ```rust
//! use optionize as patches;
//! use patches::Upgrade;
//!
//! #[patches::optionized(crate = patches)]
//! struct Config { port: u16 }
//!
//! assert_eq!(ConfigOptional { port: Some(8080) }.upgrade().unwrap().port, 8080);
//! ```

#![no_std]

extern crate alloc;
extern crate self as optionize;

/// Generates an optionized version of a struct, replacing its fields with `Option<Value>` where applicable,
/// and implements conversion and merge logic for partial updates and builders.
///
/// This macro generates a new struct (by default named `{OriginalName}Optional`) and implements [`Downgrade`] and
/// [`Upgrade`] for converting between the full and the partial struct, [`Merge`] for combining partial ones, and
/// [`Patch`] and [`TryPatch`] for updating the full one.
/// It also provides [`Retain`], whose `retain` works when the compared fields support
/// equality; no additional attribute is needed.
///
/// ## Struct-level attributes
///
/// Configure the mapping with
/// `#[optionize(name = "...", attrs(...), wrapped(attrs(...)), partial, marked, default)]`,
/// optionally selecting either `object = ...` or `subject = ...`.
/// Use `#[optionized(crate = path)]` to override automatic crate-path detection.
///
/// Every function in an option, here and on fields, can have a `where` clause in front of it,
/// as in `default(where Value: Trait function)` or `with(from(where Value: Trait function))`.
/// Only the operations that call the function then require the bounds of the clause.
/// Both the clause and the function may end in a comma.
///
/// - `name`: Overrides the generated struct's name. Use `{}` as a placeholder for the original struct name.
///   A leading `&`, as in `"&{}Raw"`, makes the object borrowed: `TryPatch`, `Patch`, and `Upgrade`
///   are implemented for `&Object` so that `upgrade` and `try_patch` do not consume the raw data.
///   `"&'a {}Raw"` names the lifetime. See [Borrowed objects](crate#borrowed-objects).
/// - `object`: Uses a user-defined optionized struct instead of generating one. The macro will only generate
///   trait implementations and will expect your object struct to match the fields it would normally generate.
///   Accepts a string template (`"pb::{}Optional<Value>"`) or an unquoted type path
///   (`pb::Config::<Value>`). In strings, `{}` is replaced with the annotated struct's name.
///   Generic arguments must be explicit; unquoted generic paths use `::<Value>`.
///   This cannot be combined with `subject`, `name`, `attrs`, `wrapped`, or `marked`.
///   `object = &path` or `object = "&'o path"` borrows the object like `name = "&{}.."` does;
///   a lifetime requires the quoted form. A lifetime that is a parameter of the struct
///   lets the subject borrow from the object.
/// - `subject`: Treats the annotated local struct as the object of an existing
///   subject, which may come from another crate. Declare ordinary object fields
///   as `Option<Value>` (aliases also work). Accepts the same string-template and
///   unquoted-path syntax as `object`.
///   A qualified path such as `<Family as Model>::Config` works in both if it has no generic
///   parameter: otherwise, `rustc` cannot tell that the implementations do not overlap.
///   This cannot be combined with `object`, struct-level `name`, or struct-level `attrs`.
/// - `attrs`: By default, the generated struct inherits all attributes from the original struct (except `#[optionize(...)]`).
///   With ordinary attributes only, `attrs(...)` replaces those attributes;
///   for example, `attrs(derive(Debug))` makes the generated struct only derive `Debug`.
///   Use `+path` to select original attributes by exact path, `..` to select all,
///   and `-path` to exclude attributes from that selection. Ordinary attributes are
///   appended afterward. Thus `attrs(.., -derive, derive(Debug))` replaces only the
///   original derive lists, preserving other original attributes.
///   Selectors accept whole attribute paths, not individual entries inside `derive(...)`.
///   Repeated lists are combined; `attrs()` alone clears inherited attributes but
///   does not reset other lists. Inherited attributes keep their order and are
///   copied at most once per original attribute; explicit attributes are not deduplicated.
/// - `wrapped(attrs(...))`: Applies the same attribute-selection rules to every field that the
///   object wraps in `Option`, before the field's own `attrs`, which selects from the result.
///   See [Attributes for every wrapped field](crate#attributes-for-every-wrapped-field).
/// - `partial`: Leaves out `Upgrade`, for objects that only update existing subjects. Skipped fields then need no default.
///   This cannot be combined with `default`.
/// - `marked`: If the original struct has type parameters or lifetimes that are not used by the generated struct (e.g., due to skipped fields),
///   the generated struct will fail to compile. `marked` injects a `PhantomData` field to consume those generic parameters.
///   - For unit structs, this changes the generated struct to a tuple struct (or a named struct if `name` is specified).
///   - Use `marked(name = my_marker)` to explicitly name the injected `PhantomData` field.
///   - `marked(attrs(...))` applies the same selection rules to the marker's default `#[doc(hidden)]` attribute.
/// - `default`: During upgrading, fills every missing field without a `default` of its own,
///   including skipped fields, from the subject's `Default::default()`. `default = value`
///   and `default(function)` supply the subject like the field option supplies the field's
///   value; the function is of type `fn(&Object) -> Subject`.
///   The subject is built at most once, only when such a field is missing. Cannot be
///   combined with `partial`.
///
/// ## Field-level attributes
///
/// `#[optionize(name = "...", attrs(...), flatten, skip, default = value, nest, as = "...", with(...))]`
///
/// - `name`: Renames a named field in the generated struct. Use `{}` as a placeholder for its original name.
///   Tuple fields cannot be renamed.
///   With `subject = ...`, names the corresponding subject field instead.
/// - `attrs`: Applies the same attribute-selection rules as struct-level `attrs`
///   to the generated field. For example, `attrs(+doc)` inherits only its documentation.
///   This cannot be combined with `object` on the struct.
/// - `flatten`: Instructs the macro **not** to wrap the field's type in `Option<Value>`. The field will have the exact same type in the generated struct,
///   so it always takes part in patching and merging, even when its own value is `None`.
/// - `skip`: Removes the field entirely from the generated struct.
///   - With `subject = ...`, declare the unmanaged subject field with its subject type;
///     the macro removes it from the local object.
///   - If skipping fields leaves a generic parameter unused in a generated object, use `marked` to consume it.
///   - Uses the same `default` as ordinary fields, implicitly defaulting to the struct's
///     `default`, or else `Default::default()`.
/// - `default`: Fills a missing field during upgrading with its subject type's `Default::default()`,
///   taking precedence over the struct's `default`.
///   `default = value` uses any expression of this type instead. `default(function)` calls any
///   expression that coerces to `fn(&Object) -> FieldType`, such as a path or a non-capturing
///   closure.
///   Skipped fields always use the default. Defaults are evaluated after initial validation, before
///   any fields are moved, and functions see the original object. Explicit clears never trigger defaults.
///   Defaults do not affect patching, merging, or retaining. They cannot be combined with
///   `flatten`, nor with `partial` on the struct.
/// - `nest`, `nest = Type`, or `nest = "Type"`: Delegates this field to a nested object that implements
///   `Merge` and `TryPatch` (and `Upgrade` when upgrading is enabled); the parent implements
///   `Patch` only when the nested object does, and `Downgrade` only when the nested subject does. Without a type, the nested object is
///   the one that `#[optionized]` generates for the field's type. If that has `object = ...`
///   instead, name the object here as well. With `subject = ...`, the declared field already
///   supplies the object type, so `nest` stands for the type of the field in the subject. Name
///   it unless `#[optionized]` has generated the nested object.
///   A written type needs its generic arguments. In strings, `{}` is replaced with the
///   annotated struct's name.
///   A field of type `Option<Child>` nests `Option<ChildOptional>`, whose patch may also clear
///   or create the child; the parent then lacks `Patch`.
/// - `as = Type` or `as = "Type"`: Maps this field to a different type in the generated object,
///   such as a tuple or an array; quote types that are not expressions, such as `"&'static str"`.
///   The two types must convert into each other with `From`, unless `with` supplies functions:
///   downgrading converts the subject's value into the object's type, while patching and
///   upgrading convert it back. Cannot be combined with `nest`, which already determines the
///   object type. With `subject = ...`, name the subject's field type instead. In strings,
///   `{}` is replaced with the annotated struct's name.
/// - `with(from = function, into = function)`: Converts an `as` field with these functions
///   instead of `From`. Relative to this field, `from` converts the `as` type into the field's
///   type and `into` converts the field's type into the `as` type. Each is any expression that
///   coerces to such a `fn`, and an omitted direction still uses `From`.
///   When only the conversion into the subject is supplied, the one back may be missing.
///   The subject then lacks `Downgrade`.
///   Requires `as`.
/// - `with(try_from = function)` or `with(try_from)`: Like `from`, but the function returns a
///   `Result` and failures become `ErrorKind::Convert`; the bare form uses `TryFrom`. The object
///   then implements only `TryPatch`. With `subject = ...`, spell it `try_into`. The direction
///   used by downgrading cannot be fallible, and each `try_` option excludes its plain one.
/// - `with(eq = function)`: Lets `retain` compare an `as` field, whose updates are otherwise
///   always kept. Like the others, the function is relative to this field: it is of type
///   `fn(&Field, &As) -> bool`, such as `PartialEq::eq` if there is one between the two types.
///   If the baseline is another object, both values have the `as` type and are compared with
///   `PartialEq` instead.
///
/// ## Field Visibility
/// The generated struct and its fields **strictly retain the visibility** of the original struct and its fields.
pub use optionize_macros::optionized;

#[cfg(test)]
mod tests;

// Compile the examples of the README with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../../README.md")]
mod readme {}

mod bounds;
mod error;
mod field;
mod merge;
mod patch;
mod retain;
mod types;
mod upgrade;

pub use bounds::{Comparable, Optionize, Same};
pub use error::{Error, ErrorCollection, ErrorKind, FieldInfo, FieldPath, TypeInfo};
pub use merge::Merge;
pub use patch::{Load, Patch, TryLoad, TryPatch};
pub use retain::{Baseline, Retain};
pub use upgrade::{Downgrade, Upgrade};

#[doc(hidden)]
pub mod __private {
    pub use optionize_macros::{Helper, Prepare, discard, expand};

    pub use crate::error::Failures;
    pub use crate::types::{Object, Optional, Subject};

    pub mod field {
        pub use crate::field::{Clone, Default, From, PartialEq, TryFrom};
        pub use crate::merge::nested::Merge;
        pub use crate::patch::nested::{Patch, TryPatch};
        pub use crate::retain::nested::Retain;
        pub use crate::upgrade::nested::{Downgrade, Upgrade};
    }
}
