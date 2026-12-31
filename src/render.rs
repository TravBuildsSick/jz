//! Writes source to the terminal, wrapping each span in its ANSI color.

use crate::analyzer::{SemanticKind, SemanticModel};

use std::io::{self, Write};

const RESET: &str = "\x1b[0m";

const COMMENT: &str = "\x1b[38;5;244m";
const KEYWORD: &str = "\x1b[38;5;141m";
const STRING: &str = "\x1b[38;5;179m";
const NUMBER: &str = "\x1b[38;5;208m";
const FUNCTION: &str = "\x1b[38;5;114m";
const TYPE: &str = "\x1b[38;5;81m";
const VARIABLE: &str = "\x1b[38;5;223m";
const OPERATOR: &str = "\x1b[38;5;176m";
const PROPERTY: &str = "\x1b[38;5;139m";
const PARAMETER: &str = "\x1b[38;5;215m";
const BUILTIN: &str = "\x1b[38;5;80m";
const BOOLEAN: &str = "\x1b[38;5;203m";
const CHARACTER: &str = "\x1b[38;5;179m";
const MACRO: &str = "\x1b[38;5;207m";
const ATTRIBUTE: &str = "\x1b[38;5;139m";
const PUNCTUATION: &str = "\x1b[38;5;102m";
const LIFETIME: &str = "\x1b[38;5;215m";
const INVALID: &str = "\x1b[38;5;196m";
const EMPHASIS: &str = "\x1b[3m";
const STRONG: &str = "\x1b[1m";

pub fn render(out: &mut impl Write, source: &str, model: &SemanticModel) -> io::Result<()> {
    let mut span_index = 0;

    for (line_number, line_with_newline) in source.split_inclusive('\n').enumerate() {
        let line = line_with_newline
            .strip_suffix('\n')
            .unwrap_or(line_with_newline);

        while span_index < model.spans.len() && model.spans[span_index].line < line_number {
            span_index += 1;
        }

        let mut cursor_byte = 0;
        let mut position = (0, 0);

        while span_index < model.spans.len() && model.spans[span_index].line == line_number {
            let span = &model.spans[span_index];

            let start_byte = utf16_to_byte(line, &mut position, span.start);

            let end_byte = utf16_to_byte(line, &mut position, span.start + span.length);

            if start_byte > line.len() || end_byte > line.len() || end_byte < start_byte {
                break;
            }

            if start_byte > cursor_byte {
                out.write_all(&line.as_bytes()[cursor_byte..start_byte])?;
            }

            let color = color_for(span.kind);

            write!(out, "{}{}{}", color, &line[start_byte..end_byte], RESET)?;

            cursor_byte = end_byte;
            span_index += 1;
        }

        if cursor_byte < line.len() {
            out.write_all(&line.as_bytes()[cursor_byte..])?;
        }

        if line_with_newline.ends_with('\n') {
            out.write_all(b"\n")?;
        }
    }

    Ok(())
}

// Resumes from `position` (byte, UTF-16 units) so a line's spans are converted
// in one pass; rescanning from column 0 was quadratic on minified files.
fn utf16_to_byte(text: &str, position: &mut (usize, usize), target: usize) -> usize {
    if target < position.1 {
        *position = (0, 0);
    }

    let (mut byte, mut units) = *position;

    for character in text[byte..].chars() {
        if units >= target {
            break;
        }

        units += character.len_utf16();
        byte += character.len_utf8();
    }

    *position = (byte, units);

    byte
}

fn color_for(kind: SemanticKind) -> &'static str {
    match kind {
        SemanticKind::Comment => COMMENT,

        SemanticKind::Keyword => KEYWORD,

        SemanticKind::String => STRING,

        SemanticKind::Number => NUMBER,

        SemanticKind::Function | SemanticKind::Method => FUNCTION,

        SemanticKind::Type => TYPE,

        SemanticKind::Variable => VARIABLE,

        SemanticKind::Parameter => PARAMETER,

        SemanticKind::Property => PROPERTY,

        SemanticKind::Operator => OPERATOR,

        SemanticKind::Builtin => BUILTIN,

        SemanticKind::Boolean => BOOLEAN,

        SemanticKind::Character => CHARACTER,

        SemanticKind::Macro => MACRO,

        SemanticKind::Attribute => ATTRIBUTE,

        SemanticKind::Punctuation => PUNCTUATION,

        SemanticKind::Lifetime => LIFETIME,

        SemanticKind::Invalid => INVALID,

        SemanticKind::Emphasis => EMPHASIS,

        SemanticKind::Strong => STRONG,

        SemanticKind::Unknown => RESET,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rescanning_utf16_to_byte(text: &str, target: usize) -> usize {
        if target == 0 {
            return 0;
        }

        let mut units = 0;

        for (byte, character) in text.char_indices() {
            if units >= target {
                return byte;
            }

            units += character.len_utf16();

            if units >= target {
                return byte + character.len_utf8();
            }
        }

        text.len()
    }

    #[test]
    fn incremental_conversion_matches_rescanning() {
        let line = "a é 😀 b😀😀c";
        let total: usize = line.chars().map(char::len_utf16).sum();

        for start in 0..=total + 2 {
            for length in 0..=total + 2 - start {
                let mut position = (0, 0);

                assert_eq!(
                    utf16_to_byte(line, &mut position, start),
                    rescanning_utf16_to_byte(line, start)
                );
                assert_eq!(
                    utf16_to_byte(line, &mut position, start + length),
                    rescanning_utf16_to_byte(line, start + length)
                );
            }
        }

        let mut position = (0, 0);

        for target in [9, 3, 12, 4, 0, 7] {
            assert_eq!(
                utf16_to_byte(line, &mut position, target),
                rescanning_utf16_to_byte(line, target)
            );
        }
    }
}
