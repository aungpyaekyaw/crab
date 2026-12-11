// Rust syntax highlighting sample.
/// A greeting with a borrowed name.
#[derive(Debug)]
pub struct Greeting<'a> {
    name: &'a str,
}

const LIMIT: usize = 42;

impl<'a> Greeting<'a> {
    pub fn welcome(&self, enabled: bool) -> String {
        let message = "Hello, editor!\n";
        let raw = r#"raw string"#;
        let letter = 'x';
        let ratio = 1.5;
        if enabled && true {
            println!("{}", self.name);
            std::println!("{}", raw);
        }
        return message.to_string();
    }
}
