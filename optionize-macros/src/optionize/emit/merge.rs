use proc_macro2::TokenStream;

use super::super::field::{FieldIr, Managed};
use super::super::mapping::Types;
use super::super::utils::span;
use super::Merge;

impl Merge<'_> {
    pub(super) fn emit(&self) -> TokenStream {
        span!(self.span);
        let krate = &self.krate;
        let Types {
            subject, object, ..
        } = &self.types;
        let fields = self
            .managed()
            .map(|(field, managed)| self.field(field, managed));
        self.implement(
            &self.params.base,
            q! { #krate::Merge<#subject> for #object },
            &self.bounds.common,
            q! {
                #[inline]
                fn merge(&mut self, other: Self) { #(#fields)* }
            },
        )
    }

    fn field(&self, field: &FieldIr, managed: &Managed) -> TokenStream {
        let (krate, ty) = (&self.krate, &field.ty);
        let member = &field.member.object;
        span!(field.span);
        match (managed.wrapped, field.nest()) {
            (true, Some(nest)) => q! {
                match (&mut self.#member, other.#member) {
                    (Option::Some(this), Option::Some(other)) => <#nest as #krate::Merge<#ty>>::merge(this, other),
                    (Option::None, Option::Some(other)) => self.#member = Option::Some(other),
                    _ => {}
                }
            },
            (true, None) => q! {
                if Option::is_some(&other.#member) {
                    self.#member = other.#member;
                }
            },
            (false, Some(nest)) => q! {
                <#nest as #krate::Merge<#ty>>::merge(&mut self.#member, other.#member);
            },
            (false, None) => q! {
                self.#member = other.#member;
            },
        }
    }
}
