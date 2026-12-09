use patches::optionized;

#[optionized(crate = patches)]
struct Config {
    #[optionize(as = i64, with(try_from, try_into))]
    value: u8,
}
