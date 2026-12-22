import json
import zlib

import conftest
import numpy as np
import pymupdf
import pytest

FIRST = "The first paragraph is inside a form XObject behind a full-page raster image layer."
SECOND = "A second paragraph further down the form is also completely covered by the raster image."
TRANSLATIONS = {FIRST: "甲" * 16, SECOND: "乙" * 16}

# Warm light tint behind the rasterized page content so pixels clearly
# distinguish the covering raster image from a pure-white OCR cover mask,
# while keeping dark text legible for DocLayout-YOLO and ocr_classification.
TINT_RGB = (245, 228, 200)


@pytest.fixture
def translate_to_chinese(monkeypatch, translate_pdf):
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


def _build_pdf_bytes(objects: list[bytes]) -> bytes:
    out = bytearray(b"%PDF-1.7\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        out += b"%010d 00000 n \n" % offset
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1,
        xref,
    )
    return bytes(out)


def _rasterize_covering_image_object(
    text_items: list[tuple[float, float, str]],
    *,
    width: int = 612,
    height: int = 792,
    fontsize: float = 11,
    dpi: int = 144,
) -> bytes:
    """Rasterize the exact same paragraphs over TINT_RGB into an opaque RGB image."""
    tmp = pymupdf.open()
    page = tmp.new_page(width=width, height=height)
    bg = tuple(c / 255.0 for c in TINT_RGB)
    page.draw_rect(page.rect, color=bg, fill=bg)
    for x, pdf_y, text in text_items:
        # Convert bottom-left PDF baseline y to PyMuPDF top-down baseline y.
        page.insert_text((x, height - pdf_y), text, fontsize=fontsize, color=(0, 0, 0))
    pix = page.get_pixmap(dpi=dpi, colorspace=pymupdf.csRGB, alpha=False)
    tmp.close()

    compressed = zlib.compress(pix.samples, 6)
    return (
        b"<< /Type /XObject /Subtype /Image /Width %d /Height %d"
        b" /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length %d >>\n"
        b"stream\n%s\nendstream"
        % (pix.width, pix.height, len(compressed), compressed)
    )


def _render_rgb(page, rect) -> np.ndarray:
    pix = page.get_pixmap(dpi=144, clip=rect, colorspace=pymupdf.csRGB, alpha=False)
    return np.frombuffer(pix.samples, dtype=np.uint8).reshape(pix.height, pix.width, 3)


def _dark_pixel_count(gray_or_rgb: np.ndarray) -> int:
    gray = gray_or_rgb.mean(axis=2)
    return int((gray < 128).sum())


def _pure_white_ratio(rgb: np.ndarray) -> float:
    return float(((rgb[:, :, 0] >= 250) & (rgb[:, :, 1] >= 250) & (rgb[:, :, 2] >= 250)).mean())


def _nested_form_with_covering_image(
    *,
    matrix: bytes = b"",
    bbox: bytes = b"/BBox [0 0 612 792]",
    outer_cm: bytes = b"",
    inner_text_ops: bytes,
    raster_items: list[tuple[float, float, str]],
    page_footer_ops: bytes = b"",
    page_has_fonts: bool = True,
) -> bytes:
    page_font_entry = b" /Font << /F_page 9 0 R >>" if page_has_fonts else b""
    page_stream = (
        b"q " + outer_cm + b" /Fm1 Do Q\n"
        b"q 612 0 0 792 0 0 cm /fzImg0 Do Q\n"
        + page_footer_ops
    )
    outer_form = b"/Fm1 Do"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792]"
            b" /Resources <<" + page_font_entry
            + b" /XObject << /Fm1 6 0 R /fzImg0 8 0 R >> >> /Contents 5 0 R >>"
        ),
        conftest.HELVETICA,
        b"<< /Length %d >>\nstream\n%s\nendstream" % (len(page_stream), page_stream),
        (
            b"<< /Type /XObject /Subtype /Form /BBox [0 0 612 792]"
            b" /Resources << /XObject << /Fm1 7 0 R >> >> /Length %d >>\nstream\n%s\nendstream"
            % (len(outer_form), outer_form)
        ),
        (
            b"<< /Type /XObject /Subtype /Form %s %s"
            b" /Resources << /Font << /F_loc 4 0 R >> >> /Length %d >>\nstream\n%s\nendstream"
            % (bbox, matrix, len(inner_text_ops), inner_text_ops)
        ),
        _rasterize_covering_image_object(raster_items),
    ]
    if page_has_fonts:
        objects.append(conftest.HELVETICA)
    return _build_pdf_bytes(objects)


def test_background_ocr_form_text_renders_above_covering_raster_image(translate_to_chinese):
    inner = (
        b"BT /F_loc 11 Tf 72 680 Td (%s) Tj ET\n"
        b"BT /F_loc 11 Tf 72 560 Td (%s) Tj ET\n"
        % (FIRST.encode("ascii"), SECOND.encode("ascii"))
    )
    footer_text = "Copyright notice footer line."
    footer = b"BT /F_page 9 Tf 72 30 Td (%s) Tj ET\n" % footer_text.encode("ascii")
    source = _nested_form_with_covering_image(
        inner_text_ops=inner,
        raster_items=[(72, 680, FIRST), (72, 560, SECOND)],
        page_footer_ops=footer,
        page_has_fonts=True,
    )

    para_rects = (
        pymupdf.Rect(70, 95, 480, 125),
        pymupdf.Rect(70, 215, 480, 245),
    )
    with pymupdf.open(stream=source) as before:
        before_imgs = [_render_rgb(before[0], r) for r in para_rects]
        # Covering raster image uses TINT_RGB, so pure-white ratio starts at 0.
        for img in before_imgs:
            assert _pure_white_ratio(img) < 0.05

    mono, _ = translate_to_chinese(source, ocr_mode="auto", adaptive_ocr_mask=False)
    with pymupdf.open(mono) as out:
        text = "".join(out[0].get_text().split())
        assert TRANSLATIONS[FIRST] in text
        assert TRANSLATIONS[SECOND] in text
        assert footer_text.replace(" ", "") in text

        # Verify visually that the white OCR mask and black translated glyphs
        # render ON TOP of the tinted covering raster image.
        for rect, before_img in zip(para_rects, before_imgs, strict=True):
            after_img = _render_rgb(out[0], rect)
            assert _pure_white_ratio(after_img) > 0.30
            assert _dark_pixel_count(after_img) > 100
            assert float(np.abs(after_img.astype(np.float32) - before_img.astype(np.float32)).mean()) > 5.0


def test_background_ocr_form_with_matrix_and_form_local_font(translate_to_chinese):
    # Inner Form has a non-identity /Matrix shifting by (+40, +100), a tight
    # local /BBox, and a Form-local font on a page with NO page-level /Font.
    # Placed so page-space positions match (72, 680) and (72, 560):
    #   x = 12 + 40 + 20 = 72
    #   y = 430 + 100 + {150, 30} = {680, 560}
    inner = (
        b"BT /F_loc 11 Tf 20 150 Td (%s) Tj ET\n"
        b"BT /F_loc 11 Tf 20 30 Td (%s) Tj ET\n"
        % (FIRST.encode("ascii"), SECOND.encode("ascii"))
    )
    source = _nested_form_with_covering_image(
        bbox=b"/BBox [0 0 520 180]",
        matrix=b"/Matrix [1 0 0 1 40 100]",
        outer_cm=b"1 0 0 1 12 430 cm",
        inner_text_ops=inner,
        raster_items=[(72, 680, FIRST), (72, 560, SECOND)],
        page_has_fonts=False,
    )

    shifted_rects = (
        pymupdf.Rect(70, 95, 500, 125),
        pymupdf.Rect(70, 215, 500, 245),
    )
    with pymupdf.open(stream=source) as before:
        before_imgs = [_render_rgb(before[0], r) for r in shifted_rects]
        for img in before_imgs:
            assert _pure_white_ratio(img) < 0.05

    mono, _ = translate_to_chinese(source, ocr_mode="auto", adaptive_ocr_mask=False)
    with pymupdf.open(mono) as out:
        text = "".join(out[0].get_text().split())
        assert TRANSLATIONS[FIRST] in text
        assert TRANSLATIONS[SECOND] in text

        for rect, before_img in zip(shifted_rects, before_imgs, strict=True):
            after_img = _render_rgb(out[0], rect)
            assert _pure_white_ratio(after_img) > 0.30
            assert _dark_pixel_count(after_img) > 100
            assert float(np.abs(after_img.astype(np.float32) - before_img.astype(np.float32)).mean()) > 5.0
