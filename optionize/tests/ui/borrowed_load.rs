use patches::{Load, optionized};

#[optionized(crate = patches)]
#[optionize(name = "&{}Raw")]
pub struct Config {
    pub port: u16,
}

pub fn load(mut config: Config, raw: ConfigRaw) {
    config.load(raw);
}
