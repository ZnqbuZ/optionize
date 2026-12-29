use patches::{Downgrade, optionized};
use std::time::Duration;

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(as = u64, with(from = Duration::from_secs))]
    pub timeout: Duration,
}

pub fn downgrade(config: Config) -> ConfigOptional {
    config.downgrade()
}
