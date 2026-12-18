import zlib

from conftest import HELVETICA, page_glyphs, parse_pages

TEXT = b"BT /F1 12 Tf 72 700 Td (Kept) Tj ET\n"


def write_pdf(path, objects):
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
    path.write_bytes(bytes(out))
    return path


def flate(data: bytes) -> bytes:
    packed = zlib.compress(data, 9)
    return b"<< /Length %d /Filter /FlateDecode >>\nstream\n" % len(packed) + packed + b"\nendstream"


def text(path) -> str:
    return "".join(g["text"] for g in page_glyphs(parse_pages(path)[0]))


def test_content_stream_over_64_mib_decoded(tmp_path):
    # Vector figures put page streams of 80-256 MiB decoded into real papers;
    # the old 64 MiB per-stream cap failed the whole document.
    content = TEXT + b" " * (80 * 1024 * 1024)
    pdf = write_pdf(
        tmp_path / "big.pdf",
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792]"
            b" /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
            HELVETICA,
            flate(content),
        ],
    )
    assert "Kept" in text(pdf)


def test_form_drawn_many_times(tmp_path):
    # One Form XObject drawn 40 times (markers in a chart) exceeded the old
    # amplification cap of 16 work units per distinct program.
    figure = b"0 0 m 1 1 l S\n" * 200
    pdf = write_pdf(
        tmp_path / "reuse.pdf",
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792]"
            b" /Resources << /Font << /F1 4 0 R >> /XObject << /Fm0 6 0 R >> >> /Contents 5 0 R >>",
            HELVETICA,
            flate(b"q /Fm0 Do Q\n" * 40 + TEXT),
            b"<< /Type /XObject /Subtype /Form /BBox [0 0 10 10] /Length %d >>\nstream\n" % len(figure)
            + figure
            + b"\nendstream",
        ],
    )
    assert "Kept" in text(pdf)
