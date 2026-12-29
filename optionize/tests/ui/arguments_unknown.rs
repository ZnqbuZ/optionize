use patches::{Downgrade, optionized};

#[optionized(crate = patches, unknown)]
#[optionize(name = "{}Patch")]
pub struct Config {
    #[optionize(flatten)]
    enabled: bool,
}

// The macro still uses the other argument, so this is no error.
pub fn patch(config: Config) -> ConfigPatch {
    config.downgrade()
}
