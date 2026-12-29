use patches::optionized;

#[optionized(crate = patches)]
struct Config {
    #[optionize(default = "localhost")]
    host: String,
}
