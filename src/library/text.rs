use anyhow::{Result, ensure};
use unicode_general_category::{GeneralCategory, get_general_category};

fn visible_content(c: char) -> bool {
    use GeneralCategory::*;
    let filler = matches!(
        c,
        '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
    );
    !filler
        && matches!(
            get_general_category(c),
            UppercaseLetter
                | LowercaseLetter
                | TitlecaseLetter
                | ModifierLetter
                | OtherLetter
                | DecimalNumber
                | LetterNumber
                | OtherNumber
                | OtherSymbol
                | MathSymbol
        )
}

pub fn validate_text(value: &str, limit: usize) -> Result<()> {
    ensure!(
        value.len() <= limit
            && value.chars().any(visible_content)
            && !value
                .chars()
                .any(|c| matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'))
            && !value.chars().any(|c| matches!(
                get_general_category(c),
                GeneralCategory::Control
                    | GeneralCategory::Format
                    | GeneralCategory::LineSeparator
                    | GeneralCategory::ParagraphSeparator
            )),
        "Expected bounded plain text"
    );
    Ok(())
}
