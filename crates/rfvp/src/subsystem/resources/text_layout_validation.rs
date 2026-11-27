use super::*;
use std::collections::BTreeMap;

fn private_fonts() -> FontEnumerator {
    let dir = std::env::var("RFVP_FONT_VERIFY_DIR").expect("set private font fixture directory");
    let mut fonts = FontEnumerator::new();
    for file in ["00-SimSun.ttc", "MS-Mincho.ttf", "Ebrima.ttf"] {
        fonts.add_font_file(&PathBuf::from(&dir).join(file)).expect("private font fixture");
    }
    fonts
}

fn item(text: &str, scale: f32, width: u16, ruby: bool) -> TextItem {
    let mut t = TextItem::new();
    t.loaded = true;
    t.w = width;
    t.h = 360;
    t.x = 8;
    t.y = 8;
    t.line_start_x = 8;
    t.line_gap_y = 8;
    t.text_size1 = 26;
    t.text_size2 = 13;
    t.text_font_idx1 = FONTFACE_MS_MINCHO;
    t.text_font_idx2 = FONTFACE_MS_MINCHO;
    t.color1 = ColorItem::black();
    t.speed = 1;
    t.ruby_text_mode = if ruby { 2 } else { 0 };
    t.set_render_scale(scale);
    t.parse_content_text(text);
    t
}

fn export(t: &TextItem, name: &str) {
    let Ok(dir) = std::env::var("RFVP_LAYOUT_OUTPUT") else { return; };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).unwrap();
    let (w, h) = t.raster_dimensions();
    let rgba = t.full_buffer.chunks_exact(4).flat_map(|p| {
        let a = p[3] as u16;
        [((p[0] as u16*a+255*(255-a))/255) as u8,
         ((p[1] as u16*a+255*(255-a))/255) as u8,
         ((p[2] as u16*a+255*(255-a))/255) as u8,255]
    }).collect::<Vec<_>>();
    image::RgbaImage::from_raw(w, h, rgba).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    let rects = t.reveal_queue.iter().map(|r| [r.rect.x,r.rect.y,r.rect.w,r.rect.h]).collect::<Vec<_>>();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_vec_pretty(&rects).unwrap()).unwrap();
}

#[test]
#[ignore = "requires local private font fixtures; run Scripts/Test-TextLayout.ps1"]
fn long_lines_wrap_identically_at_all_device_scales() {
    let fonts = private_fonts();
    let gaiji = GaijiManager::new();
    for scale in [1.0, 1.5, 2.0, 3.0] {
        let mut t = item(&"甲".repeat(20), scale, 120, false);
        t.rasterize_full(&fonts, &gaiji).unwrap();
        assert_eq!(t.reveal_queue.len(),20, "missing glyph at {scale}");
        let mut lines = BTreeMap::<i32,usize>::new();
        for r in &t.reveal_queue { *lines.entry(r.rect.y).or_default()+=1; }
        assert_eq!(lines.values().copied().collect::<Vec<_>>(), vec![4,4,4,4,4], "scale={scale}");
        for r in &t.reveal_queue {
            assert!(r.rect.x>0 && r.rect.right()<(t.w as f32*scale) as i32);
            assert!(r.rect.y>0 && r.rect.bottom()<(t.h as f32*scale) as i32);
        }
        export(&t, &format!("wrap-{scale}"));
    }
}

#[test]
#[ignore = "requires local private font fixtures; run Scripts/Test-TextLayout.ps1"]
fn punctuation_stays_with_preceding_line() {
    let fonts = private_fonts();
    let gaiji = GaijiManager::new();
    for scale in [1.0,1.5,2.0,3.0] {
        let mut t = item("甲甲甲，乙乙乙。",scale,120,false);
        t.wrap_reserve_right=26;
        t.rasterize_full(&fonts,&gaiji).unwrap();
        assert_eq!(t.reveal_queue.len(),8);
        let q=&t.reveal_queue;
        // Punctuation has a lower ink box, so compare its line band, not ink-top equality.
        let line_h=(34.0*scale) as i32;
        assert!(q[3].rect.y < line_h);
        assert!(q[4].rect.y >= line_h && q[7].rect.y >= line_h);
        assert!(q[7].rect.y < line_h*2);
        export(&t,&format!("punctuation-{scale}"));
    }
}

#[test]
#[ignore = "requires local private font fixtures; run Scripts/Test-TextLayout.ps1"]
fn ruby_occupies_separate_upper_cell_and_wraps_as_unit() {
    let fonts = private_fonts();
    let gaiji = GaijiManager::new();
    for scale in [1.0,1.5,2.0,3.0] {
        let mut t = item("甲甲[かんじ|漢字]乙",scale,100,true);
        t.rasterize_full(&fonts,&gaiji).unwrap();
        assert_eq!(t.reveal_queue.len(),4);
        let q=&t.reveal_queue;
        assert!(q[2].rect.y>q[0].rect.y, "ruby group must move together to next line");
        let line_h=47.0*scale;
        let (w,h)=t.raster_dimensions();
        let top=((8.0+47.0)*scale) as usize;
        let split=((8.0+47.0+13.0)*scale) as usize;
        let count_rows=|start:usize,end:usize| (start..end.min(h as usize)).filter(|&y| t.full_buffer[(y*w as usize*4)..((y+1)*w as usize*4)].chunks_exact(4).any(|p|p[3]!=0)).count();
        assert!(count_rows(top,split)>0,"ruby must be visible");
        assert!(count_rows(split,(8.0*scale+2.0*line_h) as usize)>0,"base must be visible");
        export(&t,&format!("ruby-{scale}"));
    }
}

#[test]
#[ignore = "requires local private font fixtures; run Scripts/Test-TextLayout.ps1"]
fn mixed_font_incremental_reveal_finishes_without_losing_pixels() {
    let fonts = private_fonts();
    let gaiji = GaijiManager::new();
    for scale in [1.0,1.5,2.0,3.0] {
        let mut t=item("中文 ABC，暂作[ためいき|叹息]。\n下一行：Latin 123 与日文かな。",scale,250,true);
        t.text_font_idx1=2; // Ebrima with CJK fallback.
        t.rasterize_full(&fonts,&gaiji).unwrap();
        assert!(t.full_buffer.chunks_exact(4).any(|p|p[3]!=0));
        assert!(t.pixel_buffer.iter().all(|&p|p==0));
        for n in 1..=t.total_chars { t.visible_chars=n;t.apply_reveal_delta_to_current_target(); }
        assert_eq!(t.pixel_buffer,t.full_buffer,"incremental reveal lost ink at {scale}");
        export(&t,&format!("mixed-{scale}"));
    }
}
#[test]
#[ignore = "requires local private font fixtures; run Scripts/Test-TextLayout.ps1"]
fn live_text_format_reflows_already_rendered_text() {
    let fonts=private_fonts();
    let gaiji=GaijiManager::new();
    let mut manager=TextManager::new();
    manager.items[0]=item(&"甲".repeat(20),1.0,120,false);
    manager.rasterize_slot_if_needed(0,&fonts,&gaiji,false).unwrap();
    let old=manager.items[0].reveal_queue.iter().map(|r|r.rect.y).collect::<std::collections::BTreeSet<_>>().len();
    manager.apply_text_format(0,None,Some(10),None,None,None,None);
    manager.rasterize_slot_if_needed(0,&fonts,&gaiji,false).unwrap();
    let new=manager.items[0].reveal_queue.iter().map(|r|r.rect.y).collect::<std::collections::BTreeSet<_>>().len();
    assert!(new>old,"TextFormat changed spacing but reused cached layout: {old}->{new}");
    export(&manager.items[0],"live-format");
}
