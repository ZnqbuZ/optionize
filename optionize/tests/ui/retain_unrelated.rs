use patches::{Retain, optionized};

#[optionized(crate = patches)]
pub struct Config {
    pub port: u16,
}

pub fn retain(mut patch: ConfigOptional, port: &u16) {
    patch.retain(port);
}
