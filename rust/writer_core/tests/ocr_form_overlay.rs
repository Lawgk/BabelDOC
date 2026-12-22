use babeldoc_ir::{
    BoundingBox, CharacterStyle, ClipPool, CurveCtmPool, CurveKind, DebugId, FontPool,
    FontResource, FontStyleFlags, FormPayload, FormulaPool, FormulaReport, GraphicOpPool,
    GraphicState, GraphicStatePool, LayoutId, PageNumber, PageObjectId, PageOcrSignals,
    ParagraphId, ParagraphLayoutRole, ParagraphOcrState, ParagraphOrigin,
    ParagraphTranslationOutcome, ParagraphTypesettingOutcome, PathOp, PdfMatrix, Point2D,
    RenderOrder, RenderScope, SourceRenderMode, SourceVisibilitySignals, StylePool,
    TranslationPath, UnicodeDecodeStatus, WriterCharacter, WriterCharacterPayload, WriterCurve,
    WriterFormInstance, WriterFormXobject, WriterIrDocument, WriterIrPage, WriterLayoutRegion,
    WriterParagraph, WriterParagraphContent, XobjId, XrefId,
};
use babeldoc_writer_core::{
    BuildOptions, FormWriteTracker, apply_page_output_with_ir_tracked, build_page_output,
};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

fn bbox(x: f64, y: f64, x2: f64, y2: f64) -> BoundingBox {
    BoundingBox { x, y, x2, y2 }
}

fn helvetica(base_font: &str) -> Dictionary {
    dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => base_font,
        "Encoding" => "WinAnsiEncoding",
    }
}

fn make_font_resource(id: babeldoc_ir::FontId, key: &str) -> FontResource {
    FontResource {
        id,
        source_key: key.to_owned(),
        name: key.to_owned(),
        encoding_length: 1,
        font_subtype: Some("Type1".to_owned()),
        type3_em_height: None,
        style_flags: FontStyleFlags {
            bold: Some(false),
            italic: Some(false),
            monospace: Some(false),
            serif: Some(false),
        },
        xref_id: None,
    }
}

fn make_base_pdf(shared_xobj_dict: bool) -> (Document, ObjectId, ObjectId, ObjectId, ObjectId, ObjectId) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page_f1_id = doc.add_object(helvetica("Helvetica"));
    let form_f1_id = doc.add_object(helvetica("Times-Roman"));
    let form_flocal_id = doc.add_object(helvetica("Courier"));
    let cjk_font_id = doc.add_object(helvetica("Helvetica-Bold"));

    let img_dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => 2,
        "Height" => 2,
        "ColorSpace" => "DeviceRGB",
        "BitsPerComponent" => 8,
    };
    let img_id = doc.add_object(Stream::new(img_dict, vec![230, 170, 90].repeat(4)));

    let form_dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "FormType" => 1,
        "BBox" => vec![0.into(), 0.into(), 200.into(), 60.into()],
        "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 40.into(), 100.into()],
        "Resources" => dictionary! {
            "Font" => dictionary! {
                "F1" => form_f1_id,
                "F_local" => form_flocal_id,
                "CJK" => cjk_font_id,
            }
        },
    };
    let form_id = doc.add_object(Stream::new(form_dict, b"BT /F_local 10 Tf (old) Tj ET".to_vec()));

    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q /Fm1 Do Q\nq 612 0 0 792 0 0 cm /ImBg Do Q\n".to_vec(),
    ));

    let xobj_dict = dictionary! {
        "Fm1" => form_id,
        "ImBg" => img_id,
    };
    let xobj_entry = if shared_xobj_dict {
        Object::Reference(doc.add_object(xobj_dict))
    } else {
        Object::Dictionary(xobj_dict)
    };

    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! {
            "Font" => dictionary! {
                "F1" => page_f1_id,
                "CJK" => cjk_font_id,
            },
            "XObject" => xobj_entry,
        },
        "Contents" => content_id,
    });

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    (doc, page_id, form_id, form_f1_id, form_flocal_id, page_f1_id)
}

fn make_ir(
    page_id: ObjectId,
    form_id: ObjectId,
    ocr_state: ParagraphOcrState,
    page_number: u32,
) -> WriterIrDocument {
    let mut gstates = GraphicStatePool::new();
    let gs_id = gstates.push(GraphicState::Chain {
        tail: None,
        target_ctm: None,
    });
    let mut ctms = CurveCtmPool::new();
    let ctm_id = ctms.push([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let mut fonts = FontPool::new();
    let f1_id = fonts.push(make_font_resource(babeldoc_ir::FontId(0), "F1"));
    let floc_id = fonts.push(make_font_resource(babeldoc_ir::FontId(1), "F_local"));
    let cjk_id = fonts.push(make_font_resource(babeldoc_ir::FontId(2), "CJK"));

    let mut styles = StylePool::new();
    let cjk_style = styles.push(CharacterStyle {
        graphic_state: gs_id,
        font_key: Some("CJK".to_owned()),
        font_size: Some(10.0),
    });
    let floc_style = styles.push(CharacterStyle {
        graphic_state: gs_id,
        font_key: Some("F_local".to_owned()),
        font_size: Some(10.0),
    });

    let form_xobj_id = XobjId(1);
    let form_scope = RenderScope::FormXobject {
        xobj_id: form_xobj_id,
    };
    let para_box = bbox(50.0, 500.0, 250.0, 520.0);

    let bg_img_form = WriterFormInstance::new(
        bbox(0.0, 0.0, 612.0, 792.0),
        gs_id,
        None,
        None,
        PdfMatrix {
            a: 612.0,
            b: 0.0,
            c: 0.0,
            d: 792.0,
            e: 0.0,
            f: 0.0,
        },
        FormPayload::XobjRef {
            name: "ImBg".to_owned(),
            target_xobj_id: None,
        },
        RenderScope::PageMainStream,
        RenderOrder::Original { order: 10, sub: 0 },
        None,
    );
    let fm1_form = WriterFormInstance::new(
        bbox(0.0, 0.0, 200.0, 60.0),
        gs_id,
        None,
        None,
        PdfMatrix {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 40.0,
            f: 100.0,
        },
        FormPayload::XobjRef {
            name: "Fm1".to_owned(),
            target_xobj_id: Some(form_xobj_id),
        },
        RenderScope::PageMainStream,
        RenderOrder::Original { order: 1, sub: 0 },
        None,
    );

    let glyph_order = if ocr_state == ParagraphOcrState::BackgroundOcr {
        RenderOrder::OcrForeground { sub: 1 }
    } else {
        RenderOrder::Original { order: 2, sub: 1 }
    };
    let src_order = if ocr_state == ParagraphOcrState::BackgroundOcr {
        RenderOrder::OcrForeground { sub: 2 }
    } else {
        RenderOrder::Original { order: 2, sub: 2 }
    };

    let ch_cjk = WriterCharacter::new(
        cjk_style,
        bbox(50.0, 505.0, 60.0, 515.0),
        glyph_order,
        10.0,
        false,
        Some(1.0),
        false,
        WriterCharacterPayload::RenderedGlyph {
            gid: 0x41,
            char_unicode: "A".to_owned(),
            scope: form_scope.clone(),
        },
    );
    let ch_floc = WriterCharacter::new(
        floc_style,
        bbox(62.0, 505.0, 72.0, 515.0),
        src_order,
        10.0,
        false,
        Some(1.0),
        false,
        WriterCharacterPayload::SourceGlyph {
            cid: 0x78,
            decode: UnicodeDecodeStatus::Decoded {
                text: "x".to_owned(),
            },
            visual_bbox: bbox(62.0, 505.0, 72.0, 515.0),
            scope: form_scope.clone(),
            render_mode: SourceRenderMode::Fill,
            visibility: SourceVisibilitySignals {
                ca_zero: false,
                white_text: false,
                clipped: false,
                occluded_by_bg: ocr_state == ParagraphOcrState::BackgroundOcr,
            },
        },
    );

    let curve_order = if ocr_state == ParagraphOcrState::BackgroundOcr {
        RenderOrder::OcrForeground { sub: i64::MAX }
    } else {
        RenderOrder::Original { order: 2, sub: 3 }
    };
    let relocated_curve = WriterCurve::new(
        bbox(50.0, 504.0, 75.0, 506.0),
        gs_id,
        None,
        form_scope.clone(),
        curve_order,
        ctm_id,
        Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        CurveKind::Path {
            fill_background: false,
            stroke_path: true,
            evenodd: false,
            primitive_rect: None,
            segments: vec![
                PathOp::MoveTo(Point2D { x: 50.0, y: 505.0 }),
                PathOp::LineTo(Point2D { x: 75.0, y: 505.0 }),
            ],
            render_in_normal_mode: true,
        },
    );

    let para = WriterParagraph::new(
        ParagraphId(1),
        ParagraphOrigin::DocumentText {
            debug_id: DebugId("test1".to_owned()),
            layout_id: LayoutId(1),
            layout_role: ParagraphLayoutRole::LlmBody,
            raw_layout_label: "plain text".to_owned(),
        },
        Some(para_box),
        Some(para_box),
        Some(cjk_style),
        vec![
            WriterParagraphContent::RenderedCharacter { value: ch_cjk },
            WriterParagraphContent::RenderedCharacter { value: ch_floc },
        ],
        form_scope,
        Some("Ax".to_owned()),
        Some(2),
        ocr_state,
        Some([255, 255, 255]),
        ParagraphTranslationOutcome::Translated {
            path: TranslationPath::LlmOnly,
            formulas: FormulaReport::empty(),
        },
        ParagraphTypesettingOutcome::Fitted {
            scale: 1.0,
            expanded_box: false,
        },
    );

    let page = WriterIrPage::new(
        PageNumber(page_number),
        PageObjectId(page_id.0),
        bbox(0.0, 0.0, 612.0, 792.0),
        PageOcrSignals {
            bg_ge50: ocr_state == ParagraphOcrState::BackgroundOcr,
            mask_only_ge50: false,
        },
        vec![WriterFormXobject::new(
            form_xobj_id,
            XrefId(form_id.0),
            Some(PdfMatrix {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: -40.0,
                f: -100.0,
            }),
            vec![f1_id, floc_id, cjk_id],
        )],
        vec![f1_id, cjk_id],
        styles,
        FormulaPool::new(),
        vec![WriterLayoutRegion::new(LayoutId(1), para_box)],
        vec![],
        vec![],
        vec![para],
        vec![],
        vec![relocated_curve],
        vec![fm1_form, bg_img_form],
    );

    WriterIrDocument::new(
        vec![page],
        vec![PageObjectId(page_id.0)],
        gstates,
        fonts,
        ctms,
        GraphicOpPool::new(),
        ClipPool::new(),
    )
}

fn page_stream_bytes(doc: &Document, page_id: ObjectId) -> String {
    let contents_id = doc
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Contents")
        .unwrap()
        .as_reference()
        .unwrap();
    let raw = doc
        .get_object(contents_id)
        .unwrap()
        .as_stream()
        .unwrap()
        .get_plain_content()
        .unwrap();
    String::from_utf8_lossy(&raw).into_owned()
}

fn resolve_xobj<'a>(doc: &'a Document, page_id: ObjectId, name: &[u8]) -> (ObjectId, &'a Stream) {
    let res = doc
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Resources")
        .unwrap();
    let res_dict = match res {
        Object::Reference(id) => doc.get_object(*id).unwrap().as_dict().unwrap(),
        Object::Dictionary(d) => d,
        _ => panic!("unexpected Resources"),
    };
    let xobjs = res_dict.get(b"XObject").unwrap();
    let xobjs_dict = match xobjs {
        Object::Reference(id) => doc.get_object(*id).unwrap().as_dict().unwrap(),
        Object::Dictionary(d) => d,
        _ => panic!("unexpected XObject"),
    };
    let id = xobjs_dict.get(name).unwrap().as_reference().unwrap();
    (id, doc.get_object(id).unwrap().as_stream().unwrap())
}

#[test]
fn background_ocr_in_form_draws_cover_and_overlay_after_covering_image() {
    let (mut doc, page_id, form_id, form_f1_id, form_flocal_id, _page_f1_id) =
        make_base_pdf(false);
    let ir = make_ir(page_id, form_id, ParagraphOcrState::BackgroundOcr, 0);

    let output = build_page_output(&ir, &ir.pages()[0], &BuildOptions::default()).unwrap();
    assert_eq!(output.overlay_forms.len(), 1);
    let overlay_name = output.overlay_forms[0].call_name.clone();

    let mut tracker = FormWriteTracker::default();
    apply_page_output_with_ir_tracked(&mut doc, &output, ir.page_objects(), &mut tracker).unwrap();

    let page_stream = page_stream_bytes(&doc, page_id);
    let fm1_pos = page_stream.find("/Fm1 Do").expect("Fm1 Do in page stream");
    let bg_pos = page_stream.find("/ImBg Do").expect("ImBg Do in page stream");
    let cover_pos = page_stream
        .find("1 g 1 G")
        .expect("OCR cover mask in page stream");
    let ov_pos = page_stream
        .find(&format!("/{overlay_name} Do"))
        .expect("overlay Do in page stream");
    assert!(fm1_pos < bg_pos, "Fm1 before ImBg:\n{page_stream}");
    assert!(bg_pos < cover_pos, "ImBg before cover mask:\n{page_stream}");
    assert!(
        cover_pos < ov_pos,
        "cover mask before overlay Do:\n{page_stream}"
    );

    // Original /Fm1 must no longer carry the cover mask or OcrForeground glyphs.
    let fm1_stream = String::from_utf8_lossy(
        &doc.get_object(form_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .get_plain_content()
            .unwrap(),
    )
    .into_owned();
    assert!(!fm1_stream.contains("1 g 1 G"), "cover leaked into Fm1");
    assert!(!fm1_stream.contains("<41>"), "translated glyph leaked into Fm1");
    assert!(!fm1_stream.contains("<78>"), "formula glyph leaked into Fm1");
    assert!(!fm1_stream.contains("75 505 l"), "formula curve leaked into Fm1");

    // Overlay Form must stay live after prune_dead_page_resources, have no /Matrix,
    // cover the cropbox, and merge /Resources child-wins (Form over Page).
    let (_ov_id, ov_stream) = resolve_xobj(&doc, page_id, overlay_name.as_bytes());
    assert!(
        ov_stream.dict.get(b"Matrix").is_err(),
        "overlay must not inherit source Form /Matrix"
    );
    let ov_bbox: Vec<f32> = ov_stream
        .dict
        .get(b"BBox")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o.as_float().unwrap())
        .collect();
    assert!(ov_bbox[0] <= 0.0 && ov_bbox[1] <= 0.0 && ov_bbox[2] >= 612.0 && ov_bbox[3] >= 792.0);

    let ov_fonts = ov_stream
        .dict
        .get(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Font")
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(ov_fonts.get(b"F_local").unwrap().as_reference().unwrap(), form_flocal_id);
    assert_eq!(
        ov_fonts.get(b"F1").unwrap().as_reference().unwrap(),
        form_f1_id,
        "child Form /F1 must win over Page /F1"
    );

    let ov_content = String::from_utf8_lossy(&ov_stream.get_plain_content().unwrap()).into_owned();
    assert!(ov_content.contains("<41>"), "translated glyph missing in overlay:\n{ov_content}");
    assert!(ov_content.contains("<78>"), "formula glyph missing in overlay:\n{ov_content}");
    assert!(ov_content.contains("75 505 l"), "formula curve missing in overlay:\n{ov_content}");
}

#[test]
fn visible_vector_in_form_creates_no_overlay() {
    let (mut doc, page_id, form_id, _form_f1_id, _form_flocal_id, _page_f1_id) =
        make_base_pdf(false);
    let ir = make_ir(page_id, form_id, ParagraphOcrState::VisibleVector, 0);

    let output = build_page_output(&ir, &ir.pages()[0], &BuildOptions::default()).unwrap();
    assert!(output.overlay_forms.is_empty());

    let mut tracker = FormWriteTracker::default();
    apply_page_output_with_ir_tracked(&mut doc, &output, ir.page_objects(), &mut tracker).unwrap();

    let fm1_stream = String::from_utf8_lossy(
        &doc.get_object(form_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .get_plain_content()
            .unwrap(),
    )
    .into_owned();
    assert!(fm1_stream.contains("<41>"));
    assert!(fm1_stream.contains("<78>"));
}

#[test]
fn shared_page_resources_xobject_disambiguates_overlay_names() {
    let (mut doc, page1_id, form_id, _form_f1_id, _form_flocal_id, _page_f1_id) =
        make_base_pdf(true);
    let shared_xobj_ref = doc
        .get_object(page1_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"XObject")
        .unwrap()
        .clone();
    let pages_id = doc
        .get_object(page1_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    let page2_content = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q /Fm1 Do Q\nq 612 0 0 792 0 0 cm /ImBg Do Q\n".to_vec(),
    ));
    let page2_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! {
            "XObject" => shared_xobj_ref,
        },
        "Contents" => page2_content,
    });
    let kids = doc
        .get_object_mut(pages_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .get_mut(b"Kids")
        .unwrap()
        .as_array_mut()
        .unwrap();
    kids.push(page2_id.into());
    doc.get_object_mut(pages_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Count", 2);

    let ir1 = make_ir(page1_id, form_id, ParagraphOcrState::BackgroundOcr, 0);
    let ir2 = make_ir(page2_id, form_id, ParagraphOcrState::BackgroundOcr, 1);

    let out1 = build_page_output(&ir1, &ir1.pages()[0], &BuildOptions::default()).unwrap();
    let out2 = build_page_output(&ir2, &ir2.pages()[0], &BuildOptions::default()).unwrap();

    let mut tracker = FormWriteTracker::default();
    let page_objects = vec![PageObjectId(page1_id.0), PageObjectId(page2_id.0)];
    apply_page_output_with_ir_tracked(&mut doc, &out1, &page_objects, &mut tracker).unwrap();
    apply_page_output_with_ir_tracked(&mut doc, &out2, &page_objects, &mut tracker).unwrap();

    let s1 = page_stream_bytes(&doc, page1_id);
    let s2 = page_stream_bytes(&doc, page2_id);
    let extract_ov = |s: &str| -> String {
        let marker = "/__babeldoc_ocr_fg_";
        let start = s.find(marker).expect("overlay Do missing") + 1;
        let end = s[start..].find(' ').unwrap() + start;
        s[start..end].to_owned()
    };
    let n1 = extract_ov(&s1);
    let n2 = extract_ov(&s2);
    assert_ne!(n1, n2, "shared /XObject dict must disambiguate overlay names");

    let (id1, _) = resolve_xobj(&doc, page1_id, n1.as_bytes());
    let (id2, _) = resolve_xobj(&doc, page2_id, n2.as_bytes());
    assert_ne!(id1, id2);
}
