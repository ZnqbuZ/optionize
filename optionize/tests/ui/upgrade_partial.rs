use patches::{Upgrade, optionized};

#[optionized(crate = patches)]
#[optionize(partial)]
pub struct Config {
    pub port: u16,
}

pub fn upgrade(_: impl Upgrade<Config>) {}

pub fn upgrade_partial(patch: ConfigOptional) {
    upgrade(patch);
}
