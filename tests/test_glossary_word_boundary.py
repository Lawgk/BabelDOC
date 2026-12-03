import pytest


@pytest.mark.parametrize(
    ("source", "text", "expected"),
    [
        ("AI", "as we said above", False),
        ("MAP", "a feature map", False),
        ("GAN", "training began", False),
        ("transformer", "Transformers are", True),
        ("graph index", "a graph\nindex", True),
        ("卷积", "卷积神经网络", True),
        ("AI", "AI-based", True),
        ("AI", "(AI)", True),
        ("GAN", "GANs", True),
        ("GAN", "gan", False),
        ("ResNet", "resnet", False),
        ("transformer", "transformers.", True),
        ("C++", "in C++ code", True),
        ("cat", "category", False),
        ("Transformer", "基于Transformer的模型", True),
    ],
)
def test_glossary_terms_match_whole_words(source, text, expected):
    from babeldoc import _rust_il

    found = _rust_il.translation_glossary_matches("g", [(source, "x", None)], text)
    assert (found == [(source, "x")]) is expected
