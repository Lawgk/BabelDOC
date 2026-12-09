import json

import conftest
import pymupdf
import pytest

FIRST = "The first paragraph is long enough to be translated."
SECOND = "A second paragraph further down the page is translated too."
# Each paragraph translates to one repeated character, so interleaved glyphs
# show up as alternating characters.
TRANSLATIONS = {FIRST: "甲" * 20, SECOND: "乙" * 20}


@pytest.fixture
def translate_to_chinese(monkeypatch, translate_pdf):
    # The echo translator's output equals its input, which the typesetter
    # draws with the source glyphs in their source order. A real translation
    # is typeset anew.
    build = conftest._EchoTranslator.build

    def build_translating():
        translator = build()
        echo = translator.do_llm_translate

        def do_llm_translate(text, rate_limit_params: dict = None):
            out = echo(text, rate_limit_params)
            if out is None:
                return None
            try:
                batch = json.loads(out)
            except ValueError:
                return TRANSLATIONS.get(out, out)
            for item in batch:
                item["output"] = TRANSLATIONS.get(item["output"], item["output"])
            return json.dumps(batch, ensure_ascii=False)

        translator.do_llm_translate = do_llm_translate
        return translator

    monkeypatch.setattr(conftest._EchoTranslator, "build", staticmethod(build_translating))
    return translate_pdf


def test_ocr_paragraphs_come_out_whole(translate_to_chinese):
    # In OCR mode the glyphs of every translated paragraph are drawn after the
    # scan, in the order the writer sorts them. Viewers copy and search text in
    # that order, so each paragraph has to come out whole rather than
    # interleaved with the others glyph by glyph.
    doc = pymupdf.open()
    page = doc.new_page(width=400, height=400)
    page.insert_text((40, 80), FIRST, fontsize=10)
    page.insert_text((40, 200), SECOND, fontsize=10)

    mono, _ = translate_to_chinese(doc.tobytes(), ocr_workaround=True)
    with pymupdf.open(mono) as out:
        text = "".join(out[0].get_text().split())

    assert TRANSLATIONS[FIRST] in text
    assert TRANSLATIONS[SECOND] in text
