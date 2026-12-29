use patches::optionized;

pub struct Raw(pub String);

pub struct Port(pub u16);

impl From<Port> for Raw {
    fn from(port: Port) -> Self {
        Self(port.0.to_string())
    }
}

#[optionized(crate = patches)]
pub struct Config {
    pub name: String,
    #[optionize(as = Raw, with(try_from))]
    pub port: Port,
}
