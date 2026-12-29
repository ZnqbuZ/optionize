#![deny(unfulfilled_lint_expectations)]
use patches::optionized;

#[optionized(crate = patches)]
#[expect(non_snake_case)]
struct Config { value: u32 }
