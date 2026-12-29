use patches::{Retain, optionized};

pub struct Connection;

#[optionized(crate = patches)]
pub struct Child {
    pub connection: Connection,
}

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(nest = ChildOptional)]
    pub child: Child,
}

pub fn retain(mut patch: ConfigOptional, current: &Config) {
    patch.retain(current);
}
