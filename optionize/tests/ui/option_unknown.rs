use patches::optionized;

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(name = "renamed", unknown)]
    pub value: String,
    pub port: u16,
}

// The macro still outputs the struct, so this is no error.
pub fn port(config: Config) -> u16 {
    config.port
}
