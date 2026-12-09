use patches::optionized;

#[optionized(crate = patches)]
struct Config {
    #[optionize(as = String, with(from = String::len, try_from))]
    value: usize,
}
