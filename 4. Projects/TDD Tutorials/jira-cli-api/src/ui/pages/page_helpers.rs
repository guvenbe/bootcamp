use ellipse::Ellipse;

pub fn get_column_string(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        format!("{text:<width$}")
    } else if width <= 3 {
        ".".repeat(width)
    } else {
        text.truncate_ellipse(width - 3).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_should_be_padded() {
        assert_eq!(get_column_string("", 6), "      ");
        assert_eq!(get_column_string("test", 6), "test  ");
        assert_eq!(get_column_string("testme", 6), "testme");
    }

    #[test]
    fn long_text_should_end_with_dots() {
        assert_eq!(get_column_string("testmetest", 6), "tes...");
        assert_eq!(get_column_string("testmetest", 4), "t...");
    }

    #[test]
    fn very_narrow_columns_should_contain_only_dots() {
        assert_eq!(get_column_string("testmetest", 3), "...");
        assert_eq!(get_column_string("testmetest", 1), ".");
        assert_eq!(get_column_string("testmetest", 0), "");
    }

    #[test]
    fn width_should_count_characters_not_bytes() {
        assert_eq!(get_column_string("café", 6), "café  ");
    }
}
