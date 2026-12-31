use gpui::{NoopTextSystem, PlatformTextSystem, px};

#[test]
fn last_glyph_uses_the_nearest_caret_boundary() {
    let system = NoopTextSystem::new();
    for text in ["标题（）", "标题()", "字", "a", "a📝"] {
        let layout = system.layout_line(text, px(40.), &[]);
        let last = text.char_indices().next_back().unwrap().0;
        let start = layout.x_for_index(last);
        let middle = (start + layout.width) / 2.;
        for x in [start, start + px(1.), middle] {
            assert_eq!(layout.closest_index_for_x(x), last, "{text} at {x:?}");
        }
        for x in [middle + px(1.), layout.width, layout.width + px(12.)] {
            assert_eq!(layout.closest_index_for_x(x), text.len(), "{text} at {x:?}");
        }
    }
}
