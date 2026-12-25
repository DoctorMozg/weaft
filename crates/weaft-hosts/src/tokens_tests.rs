use super::*;

#[test]
fn empty_is_zero() {
    assert_eq!(count("", Tokenizer::Cl100kBase), 0);
}

#[test]
fn counts_are_exact_per_tokenizer() {
    let multilingual = "Привет, мир! こんにちは世界";
    let cases = [
        ("english cl100k", "Hello, world!", Tokenizer::Cl100kBase, 4),
        ("english o200k", "Hello, world!", Tokenizer::O200kBase, 4),
        (
            "multilingual cl100k",
            multilingual,
            Tokenizer::Cl100kBase,
            12,
        ),
        ("multilingual o200k", multilingual, Tokenizer::O200kBase, 8),
        (
            "gemini reuses cl100k",
            multilingual,
            Tokenizer::GeminiApprox,
            12,
        ),
    ];
    for (case, text, tokenizer, expected) in cases {
        assert_eq!(count(text, tokenizer), expected, "{case}");
    }
}
