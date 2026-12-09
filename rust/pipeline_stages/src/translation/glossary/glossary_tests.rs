use super::*;
use crate::runtime::shared_context::SharedContextRoot;

fn glossary(sources: &[&str]) -> Glossary {
    Glossary::new(
        "test",
        sources
            .iter()
            .map(|source| GlossaryEntry::new(*source, format!("<{source}>")))
            .collect(),
    )
    .expect("valid glossary")
}

fn matches(source: &str, text: &str) -> bool {
    !glossary(&[source]).active_entries_for_text(text).is_empty()
}

fn sources(glossary: &Glossary, text: &str) -> Vec<String> {
    glossary
        .active_entries_for_text(text)
        .into_iter()
        .map(|(source, _)| source)
        .collect()
}

#[track_caller]
fn check(cases: &[(&str, &str, bool)]) {
    for (source, text, expected) in cases {
        assert_eq!(
            matches(source, text),
            *expected,
            "{source:?} in {text:?} should {}match",
            if *expected { "" } else { "not " }
        );
    }
}

#[test]
fn product_examples() {
    check(&[
        ("AI", "as we said above", false),
        ("MAP", "a feature map", false),
        ("GAN", "training began", false),
        ("transformer", "Transformers are", true),
        ("graph index", "a graph\nindex", true),
        ("卷积", "卷积神经网络", true),
        ("AI", "AI-based", true),
        ("AI", "(AI)", true),
        ("GAN", "GANs", true),
        ("GAN", "gan", false),
        ("ResNet", "resnet", false),
        ("transformer", "transformers.", true),
        ("C++", "in C++ code", true),
        ("cat", "category", false),
    ]);
}

#[test]
fn latin_edges_need_a_word_boundary() {
    check(&[
        ("AI", "AI", true),
        ("AI", "use AI now", true),
        ("AI", "AI's role", true),
        ("AI", "AI_model", true),
        ("AI", "FAIR", false),
        ("AI", "AIM", false),
        ("AI", "2AI", false),
        ("AI", "AI2", false),
        ("v2", "v2 and v3", true),
        ("v2", "v20", false),
        ("COVID-19", "COVID-19.", true),
        ("COVID-19", "COVID-190", false),
        ("3D", "3D printing", true),
        ("3D", "13D", false),
    ]);
}

#[test]
fn non_ascii_letters_and_digits_continue_a_word() {
    check(&[
        ("caf", "café", false),
        ("cafe", "cafe\u{301}", false),
        ("AI", "αAI", false),
        ("AI", "AIβ", false),
        ("AI", "ДAI", false),
        ("AI", "AI２", false),
        ("naïve", "naïve Bayes", true),
        ("naïve", "naïveté", false),
        ("été", "l'été", true),
        ("été", "étés", true),
    ]);
}

#[test]
fn each_side_is_checked_on_its_own() {
    check(&[
        ("C++", "C++11", true),
        ("C++", "ObjC++", false),
        ("GPT-4模型", "the GPT-4模型 works", true),
        ("GPT-4模型", "XGPT-4模型", false),
        ("-based", "AI-based", true),
        ("β-catenin", "aβ-catenin", true),
        ("β-catenin", "β-catenins", true),
        ("β-catenin", "β-catenin2", false),
    ]);
}

#[test]
fn scripts_without_spaces_do_not_continue_a_latin_word() {
    check(&[
        ("Transformer", "基于Transformer的模型", true),
        ("GPT-4", "使用GPT-4模型", true),
        ("GAN", "GANを用いた", true),
        ("GAN", "GAN을 사용", true),
        ("AI", "ใช้AIใน", true),
        ("AI", "「AI」", true),
    ]);
}

#[test]
fn edges_outside_latin_match_as_substrings() {
    check(&[
        ("卷积", "卷积神经网络", true),
        ("神经", "卷积神经网络", true),
        ("α", "αβ", true),
        ("сеть", "сети и сетью", true),
        ("(AI)", "x(AI)y", true),
    ]);
}

#[test]
fn plural_s_or_es_after_a_latin_letter() {
    check(&[
        ("process", "processes", true),
        ("process", "processed", false),
        ("GAN", "GANs", true),
        ("GAN", "GANS", false),
        ("GAN", "GANes", true),
        ("cat", "cats", true),
        ("cat", "catsup", false),
        ("cat", "catesby", false),
        ("graph index", "graph indexes", true),
        ("transformer", "TRANSFORMERS", false),
        ("GPT-4", "GPT-4s", false),
        ("v2", "v2s", false),
    ]);
}

#[test]
fn uppercase_after_the_first_letter_makes_a_term_case_sensitive() {
    check(&[
        ("transformer", "Transformer", true),
        ("transformer", "TRANSFORMER", true),
        ("Transformer", "transformer", true),
        ("MAP", "MAP", true),
        ("MAP", "Map", false),
        ("ResNet", "ResNet", true),
        ("ResNet", "Resnet", false),
        ("iPhone", "iPhone", true),
        ("iPhone", "iphone", false),
        ("iPhone", "IPhone", false),
        ("mRNA", "mRNA", true),
        ("mRNA", "MRNA", false),
        ("New York", "new york", false),
        ("New york", "new york", true),
    ]);
}

#[test]
fn whitespace_inside_a_term_matches_any_whitespace_run() {
    check(&[
        ("graph index", "graph \t\n index", true),
        ("graph  index", "graph index", true),
        ("graph\nindex", "graph index", true),
        ("graph index", "graphindex", false),
        (" AI ", "use AI now", true),
        (" AI ", "said", false),
    ]);
}

#[test]
fn empty_and_whitespace_only_sources_are_dropped() {
    let mixed = glossary(&["  ", "", "AI"]);
    assert_eq!(mixed.entries.len(), 1);
    assert_eq!(sources(&mixed, "a b AI c"), ["AI"]);
    assert!(sources(&glossary(&[" "]), "a b").is_empty());
    assert!(glossary(&[""]).entries.is_empty());
}

#[test]
fn other_terms_ignore_case_beyond_ascii() {
    check(&[
        ("état", "État de l'art", true),
        ("über", "Über alles", true),
        ("нейрон", "Нейрон", true),
        ("οδός", "ΟΔΌΣ", true),
        ("ΟΔΌΣ", "οδός", false),
        ("ÉTAT", "État", false),
        ("état", "États", true),
    ]);
}

#[test]
fn hits_after_a_fold_that_changes_length_map_back_to_the_text() {
    // "İ" folds to "i" plus a combining dot: one byte longer.
    check(&[
        ("AI", "İ AI", true),
        ("MAP", "İİ map", false),
        ("MAP", "İİ map MAP", true),
        ("AI", "İAI", false),
        ("i", "İ", false),
    ]);
}

#[test]
fn a_rejected_occurrence_does_not_hide_a_later_one() {
    check(&[
        ("AI", "as we said above, AI helps", true),
        ("MAP", "a feature map and the MAP estimate", true),
        ("GAN", "it began with a GAN", true),
        ("cat", "a category of cats", true),
    ]);
}

#[test]
fn entries_keep_order_of_first_accepted_occurrence() {
    let glossary = glossary(&["AI", "MAP", "GAN", "network"]);
    assert_eq!(
        sources(&glossary, "said map: GAN and MAP, networks, GAN, AI"),
        ["GAN", "MAP", "network", "AI"]
    );
}

#[test]
fn overlapping_terms_both_match() {
    let glossary = glossary(&["network", "neural network", "graph", "graph index"]);
    let mut found = sources(&glossary, "neural networks on graph indexes");
    found.sort();
    assert_eq!(found, ["graph", "graph index", "network", "neural network"]);
}

#[test]
fn deduplication_keeps_the_first_spelling_and_its_case_rule() {
    let glossary = Glossary::new(
        "test",
        vec![
            GlossaryEntry::new("MAP", "最大后验"),
            GlossaryEntry::new("map", "地图"),
            GlossaryEntry::new("graph  index", "图索引"),
            GlossaryEntry::new("Graph Index", "x"),
        ],
    )
    .unwrap();
    assert_eq!(glossary.entries.len(), 2);
    assert!(glossary.active_entries_for_text("a feature map").is_empty());
    assert_eq!(
        glossary.active_entries_for_text("MAP on a graph index"),
        [
            ("MAP".to_owned(), "最大后验".to_owned()),
            ("graph  index".to_owned(), "图索引".to_owned()),
        ]
    );
}

#[test]
fn auto_extracted_glossary_uses_the_same_rules() {
    let glossary = finalize_terms(
        "auto",
        &[
            ("GAN".to_owned(), "生成对抗网络".to_owned()),
            ("GAN".to_owned(), "生成对抗网络".to_owned()),
            ("transformer".to_owned(), "变换器".to_owned()),
        ],
    )
    .unwrap()
    .unwrap();
    assert_eq!(sources(&glossary, "training began"), Vec::<String>::new());
    assert_eq!(
        sources(&glossary, "GANs and Transformers"),
        ["GAN", "transformer"]
    );
    assert_eq!(
        glossary.to_csv(),
        "source,target,tgt_lng\r\nGAN,生成对抗网络,\r\ntransformer,变换器,\r\n"
    );
}

#[test]
fn large_glossary_still_matches_by_the_rules() {
    let mut entries: Vec<GlossaryEntry> = (0..50_000)
        .map(|index| GlossaryEntry::new(format!("term{index}"), format!("t{index}")))
        .collect();
    entries.push(GlossaryEntry::new("AI", "人工智能"));
    let glossary = Glossary::new("big", entries).unwrap();
    assert_eq!(
        sources(&glossary, "we said term12 and term123x, then AI"),
        ["term12", "AI"]
    );
}

#[test]
fn user_terms_come_first_and_shadow_auto_extracted_ones() {
    let user = Glossary::new("mine", vec![GlossaryEntry::new("MAP", "最大后验")]).unwrap();
    let root = SharedContextRoot::new(vec![user]);
    for (source, target) in [("map", "地图"), ("GAN", "生成对抗网络")] {
        root.add_raw_extracted_term_pair(source.to_owned(), target.to_owned());
    }
    root.finalize_auto_extracted_glossary().unwrap();
    let glossaries = root.get_glossaries_for_translation(true);
    let names = glossaries
        .iter()
        .map(|glossary| glossary.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    assert_eq!(names[0], "mine");
    // The auto-extracted "map" is the user's MAP, so only GAN is left of it.
    let text = "a feature map of GANs and the MAP estimate";
    assert_eq!(sources(&glossaries[0], text), ["MAP"]);
    assert_eq!(sources(&glossaries[1], text), ["GAN"]);
    assert!(sources(&glossaries[0], "a feature map").is_empty());
}
