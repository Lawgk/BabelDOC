"""Text a Form XObject paints outside its /BBox is clipped away and must not be parsed.

MDPI typesets Word submissions by placing each whole manuscript page as a figure and
letting the Form's BBox crop it to the figure, so the page's body text sits hidden
under the real text and was being translated over it.
"""


def stream(content: bytes, entries: bytes) -> bytes:
    return (
        b"<< /Type /XObject /Subtype /Form %s /Length %d >>\nstream\n%s\nendstream"
        % (entries, len(content), content)
    )


def form(content: bytes, entries: bytes = b"/BBox [100 100 300 200]") -> dict:
    return {
        "resources": b" /XObject << /Fm1 6 0 R >>",
        "extra_objects": [stream(content, entries)],
    }


BODY = b"BT /F1 12 Tf 72 700 Td (Body) Tj ET\n"


def test_text_outside_the_bbox_is_dropped(page_words):
    inner = (
        b"BT /F1 12 Tf 120 150 Td (Inside) Tj ET BT /F1 12 Tf 120 500 Td (Hidden) Tj ET"
    )
    words = page_words(BODY + b"/Fm1 Do\n", ["Body", "Inside", "Hidden"], **form(inner))
    assert set(words) == {"Body", "Inside"}


def test_bbox_follows_the_form_matrix_and_ctm(page_words):
    # BBox 0..100 shifted by the Matrix to x 200..300, then by the cm to y 300..400.
    inner = (
        b"BT /F1 12 Tf 10 50 Td (Shifted) Tj ET BT /F1 12 Tf 150 50 Td (Beyond) Tj ET"
    )
    pdf = form(inner, b"/BBox [0 0 100 100] /Matrix [1 0 0 1 200 0]")
    words = page_words(b"q 1 0 0 1 0 300 cm /Fm1 Do Q\n", ["Shifted", "Beyond"], **pdf)
    assert set(words) == {"Shifted"}
    assert abs(words["Shifted"][0] - 210) < 1


def test_nested_forms_clip_to_both_bboxes(page_words):
    # The inner Form's BBox reaches past the outer one; only their overlap shows.
    inner = b"BT /F1 12 Tf 120 150 Td (Both) Tj ET BT /F1 12 Tf 400 150 Td (InnerOnly) Tj ET"
    outer = b"/Fm2 Do BT /F1 12 Tf 120 650 Td (Outside) Tj ET"
    pdf = {
        "resources": b" /XObject << /Fm1 6 0 R >>",
        "extra_objects": [
            stream(
                outer,
                b"/BBox [100 100 300 300] /Resources << /Font << /F1 4 0 R >>"
                b" /XObject << /Fm2 7 0 R >> >>",
            ),
            stream(inner, b"/BBox [100 100 500 200]"),
        ],
    }
    words = page_words(b"/Fm1 Do\n", ["Both", "InnerOnly", "Outside"], **pdf)
    assert set(words) == {"Both"}


def test_degenerate_bbox_clips_nothing(page_words):
    inner = b"BT /F1 12 Tf 120 500 Td (Kept) Tj ET"
    words = page_words(b"/Fm1 Do\n", ["Kept"], **form(inner, b"/BBox [0 0 0 0]"))
    assert "Kept" in words


def test_missing_bbox_clips_nothing(page_words):
    inner = b"BT /F1 12 Tf 120 500 Td (Kept) Tj ET"
    words = page_words(b"/Fm1 Do\n", ["Kept"], **form(inner, b""))
    assert "Kept" in words
