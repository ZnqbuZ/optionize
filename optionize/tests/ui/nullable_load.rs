use patches::{Load, optionized};

#[optionized(crate = patches)]
pub struct Tls {
    pub cert: String,
}

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(nest)]
    pub tls: Option<Tls>,
}

pub fn load(mut config: Config, patch: ConfigOptional) {
    config.load(patch);
}
