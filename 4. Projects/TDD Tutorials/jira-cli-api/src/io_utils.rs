use std::io::{self, BufRead};

/// `None` means that the input has ended.
fn read_line(input: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line),
    }
}

pub fn next_command() -> Option<String> {
    read_line(&mut io::stdin().lock())
}

pub fn get_user_input() -> String {
    next_command().unwrap_or_default()
}

pub fn wait_for_key_press() {
    io::stdin().read_line(&mut String::new()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_input_should_differ_from_an_empty_line() {
        let mut input = "q\n\n".as_bytes();
        assert_eq!(read_line(&mut input), Some("q\n".to_owned()));
        assert_eq!(read_line(&mut input), Some("\n".to_owned()));
        assert_eq!(read_line(&mut input), None);
    }
}
