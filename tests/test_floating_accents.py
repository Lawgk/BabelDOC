import pymupdf
from conftest import build_pdf

BOLD = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"

# Helvetica at 12pt: the spacing accents (WinAnsi 0x88 circumflex, 0xA8
# dieresis) are 3.996pt wide. TJ kerning strikes each accent over its letter,
# 0.9pt clear of the neighbouring letter so no gap reads as a word space.
PAGE = (
    # Advent 3B2 draws the letter, then moves back and strikes the accent
    # over it; TeX's \accent draws the accent first.
    b"BT /F1 12 Tf 72 700 Td [(Visitors from T) -75 (\\210) 408"
    b" (ACHE met in Mittelha) 408 (\\250) -75 (usern last week.)] TJ ET\n"
    # A second style in the paragraph sends it down the rich-text path.
    b"BT /F1 12 Tf 72 600 Td [(The office in Zu) 408 (\\250) -75 (rich is )] TJ"
    b" /F2 12 Tf (open) Tj /F1 12 Tf ( every day for visitors.) Tj ET\n"
)

# Automatic term extraction is on, and its prompt reaches the echo
# translator whole. It quotes every paragraph, so it is checked on its own.
TERM_PROMPT = "Extract key terms from the text"


def _sent(inputs):
    """(paragraphs sent for translation, term-extraction prompts)"""
    terms = [text for text in inputs if TERM_PROMPT in text]
    return [text for text in inputs if TERM_PROMPT not in text], terms


def test_floating_accents_reach_the_translator_as_accented_letters(translate_pdf, tmp_path):
    source = build_pdf(PAGE, extra_fonts={b"F2": BOLD})
    mono, _ = translate_pdf(source)
    paragraphs, terms = _sent(translate_pdf.inputs)
    assert terms
    for sent in (" | ".join(paragraphs), " | ".join(terms)):
        for word in ("TÂCHE", "Mittelhäusern", "Zürich"):
            assert word in sent
        for leftover in ("¨", "ˆ"):
            assert leftover not in sent
    # The echo comes back unchanged, so each paragraph keeps its source
    # glyphs: the letter and its accent are both still drawn.
    (tmp_path / "source.pdf").write_bytes(source)
    with pymupdf.open(tmp_path / "source.pdf") as before, pymupdf.open(mono) as after:
        assert after[0].get_text() == before[0].get_text()


def test_free_standing_accents_are_left_alone(translate_pdf):
    # A dieresis after a gap is not over any letter.
    translate_pdf(
        build_pdf(b"BT /F1 12 Tf 72 700 Td (The mark a \\250 stays apart from it.) Tj ET\n")
    )
    paragraphs, _ = _sent(translate_pdf.inputs)
    assert paragraphs
    assert "ä" not in " | ".join(translate_pdf.inputs)
