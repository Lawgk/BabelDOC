from conftest import parse_pages

PAGE = b"<< /Type /Page /Parent %d 0 R /MediaBox [0 0 612 792] /Contents %d 0 R >>"
CONTENT = b"<< /Length 0 >>\nstream\n\nendstream"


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


def test_root_count_given_as_an_indirect_object(tmp_path):
    # As Antenna House writes it: /Count 6 0 R. Read as 0, the page tree
    # walk no longer agreed with it and the document parsed to no pages.
    pdf = write_pdf(
        tmp_path / "root.pdf",
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 6 0 R >>",
            PAGE % (2, 5),
            PAGE % (2, 5),
            CONTENT,
            b"2",
        ],
    )
    assert len(parse_pages(pdf)) == 2


def test_inner_count_given_as_an_indirect_object(tmp_path):
    # The inner node has no /Type, so the strict walk gives up and the
    # Count-guided fallback has to skip over it by its /Count.
    pdf = write_pdf(
        tmp_path / "inner.pdf",
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 2 >>",
            b"<< /Parent 2 0 R /Kids [4 0 R 5 0 R] /Count 7 0 R >>",
            PAGE % (3, 6),
            PAGE % (3, 6),
            CONTENT,
            b"2",
        ],
    )
    assert len(parse_pages(pdf)) == 2
