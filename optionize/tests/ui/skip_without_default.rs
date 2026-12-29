use patches::optionized;

pub struct Connection;

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(skip)]
    pub connection: Connection,
}
