use super::*;

#[test]
fn gallery_program_parses_and_renders_complete() {
    let mut s = State {
        scene: DemoScene::Gallery,
        phase: Phase::Held,
        ..Default::default()
    };
    push_up_to(&mut s, gallery_program::GALLERY_PROGRAM.len());
    let tree = s.ui.controller.tree().expect("gallery root");
    assert_eq!(tree.name, "Stack");
    assert!(!s.ui.controller.overflowed());
    let problems: Vec<String> =
        s.ui.controller
            .problems()
            .iter()
            .filter(|p| !p.warning)
            .map(|p| format!("{} {:?}", p.code, p.message))
            .collect();
    assert!(problems.is_empty(), "gallery evaluates clean: {problems:?}");
    let rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
    for frag in ["Speed", "Cost", "Quality", "Risk"] {
        assert!(
            has_label(&rt, |n| n == frag),
            "radar vertex label {frag} rendered"
        );
    }
    assert!(
        has_label(&rt, |n| n == "Donut pie"),
        "donut pie section rendered"
    );
    assert!(
        has_label(&rt, |n| n.contains("Flights")),
        "pie legend rendered"
    );
}

/// Key `5` switches to the gallery mid-stream and the gallery
/// replay then completes hands-off (including its model edit),
/// resting with no wake pending.
#[test]
fn gallery_replay_completes_hands_off_via_key5() {
    let mut rt = replay_runtime();
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    press(&mut rt, rune::Key::Text("5".into()));
    assert_eq!(rt.state.scene, DemoScene::Gallery, "`5` switched scene");
    assert_eq!(rt.state.phase, Phase::Streaming);
    let frames = run_hands_off(&mut rt, 8000);
    assert!(frames > 10, "gallery replay frames by itself: {frames}");
    assert_eq!(rt.state.sent, gallery_program::GALLERY_PROGRAM.len());
    assert_eq!(rt.state.phase, Phase::Done, "gallery edit applied");
    assert!(rt.state.ui.controller.finished());
    assert!(
        has_label(&rt, |n| n.contains("renderer tour · updated")),
        "gallery edit heading rendered"
    );
    assert!(
        rt.next_wake().is_none(),
        "gallery replay rests with no wake: {:?}",
        rt.next_wake()
    );
}

/// The gallery program streams over the same SSE path as travel
/// and ops: `/gallery/sse` deltas + edit + done complete
/// hands-off and the incremental edit lands.
#[test]
fn gallery_sse_stream_completes_hands_off() {
    let (base, mut server) = spawn_fixture();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut s = init();
        s.scene = DemoScene::Travel;
        s.phase = Phase::Idle;
        s.scene = DemoScene::Gallery;
        s.endpoint = TextEdit::new(format!("{base}/gallery/sse"));
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt.update(|st: &mut State, _: &mut Tx| connect(st));
        let start = std::time::Instant::now();
        while rt.state.transport.is_some() && start.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            let wait = rt.next_wake().unwrap_or_default();
            rt.frame(wait.as_secs_f64().max(0.001));
        }
        assert!(rt.state.transport.is_none(), "gallery transport finished");
        assert!(rt.state.net_done, "gallery SSE reached done");
        assert!(rt.state.net_error.is_none(), "clean gallery SSE");
        assert!(rt.state.ui.controller.finished());
        assert!(
            rt.state
                .ui
                .controller
                .source()
                .contains("Your drafts stay yours"),
            "gallery edit event merged into the document"
        );
        assert!(
            has_label(&rt, |n| n.contains("renderer tour · updated")),
            "gallery edit heading rendered after SSE"
        );
    }));
    let _ = server.kill();
    let _ = server.wait();
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Typed-key guard for `4`: with the gallery note field focused,
/// `4` types into the draft and does not switch; after blur the
/// same key switches back to travel.
#[test]
fn gallery_key4_types_in_focused_note_and_switches_when_unfocused() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    let note_key = draft_of(&rt, "note");
    tap_scrolled(&mut rt, &note_key);
    assert!(
        focused(&rt).contains("note"),
        "note field focused: {}",
        focused(&rt)
    );
    type_text(&mut rt, "4");
    assert!(
        rt.state.ui.edits[&note_key].text.ends_with('4'),
        "typed 4 landed in the note: {:?}",
        rt.state.ui.edits[&note_key].text
    );
    assert_eq!(
        rt.state.scene,
        DemoScene::Gallery,
        "typed key did not switch scene"
    );
    rt.update(|_: &mut State, tx: &mut Tx| tx.blur());
    rt.frame(1.0 / 60.0);
    press(&mut rt, rune::Key::Text("4".into()));
    assert_eq!(
        rt.state.scene,
        DemoScene::Travel,
        "unfocused `4` switches scene"
    );
}

/// Markdown links in the gallery go through the host allowlist:
/// the burnthechat.com click is reported in the footer as allowed
/// (never auto-opened), the example.com click as blocked.
#[test]
fn gallery_markdown_links_show_allowlist_and_blocked_in_footer() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    let links = rt.find_all_by_role("link", "the guide");
    assert_eq!(links.len(), 1, "one allowlisted link: {links:?}");
    let link_key = links[0].key.clone().expect("link key");
    scroll_to(&mut rt, &link_key);
    tap(&mut rt, &link_key);
    assert!(
        rt.state
            .last_event
            .contains("link allowed by host policy (not auto-opened)"),
        "allowed click shown in footer: {:?}",
        rt.state.last_event
    );
    assert!(
        rt.state
            .last_event
            .contains("https://burnthechat.com/guide"),
        "allowed URL shown: {:?}",
        rt.state.last_event
    );
    // The rendered footer line itself carries the host event
    // (regression: the real window kept showing the idle hint).
    assert!(
        hint_text(&rt).contains("link allowed by host policy (not auto-opened)"),
        "footer renders allowed host event: {:?}",
        hint_text(&rt)
    );
    let links = rt.find_all_by_role("link", "the blocked link");
    assert_eq!(links.len(), 1, "one blocked link: {links:?}");
    let link_key = links[0].key.clone().expect("blocked link key");
    scroll_to(&mut rt, &link_key);
    tap(&mut rt, &link_key);
    assert!(
        rt.state.last_event.contains("Blocked open_url / link"),
        "blocked click shown in footer: {:?}",
        rt.state.last_event
    );
    assert!(
        rt.state.last_event.contains("https://example.com/steal"),
        "blocked URL shown: {:?}",
        rt.state.last_event
    );
    assert!(
        hint_text(&rt).contains("Blocked open_url / link"),
        "footer renders blocked host event: {:?}",
        hint_text(&rt)
    );
}

/// Gallery table select edits write back to state and ride the
/// validated submission (the footer summary); the unlabeled
/// ListItem whole-item action reveals its callout.
#[test]
fn gallery_table_select_writes_back_and_list_item_shows_result() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    // Unlabeled ListItem: tap the row's press target, callout appears.
    let tree = rt.accessibility_json();
    fn find_press_key(node: &serde_json::Value) -> Option<String> {
        if let Some(k) = node.get("key").and_then(|v| v.as_str())
            && k.contains("pickItem")
            && k.contains("press")
        {
            return Some(k.to_string());
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(find_press_key)
    }
    let row_key = find_press_key(&tree).unwrap_or_else(|| {
        let row = find_by_name(&tree, &|n: &str| n == "Open the Kyoto row")
            .unwrap_or_else(|| panic!("list item row rendered"));
        row.get("key")
            .and_then(|k| k.as_str())
            .expect("row key")
            .to_string()
    });
    scroll_to(&mut rt, &row_key);
    tap(&mut rt, &row_key);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        has_label(&rt, |n| n == "List item opened"),
        "list item action revealed its callout"
    );
    assert!(
        rt.state.last_event.contains("gallery list item opened"),
        "list action reached the host footer: {:?}",
        rt.state.last_event
    );
    assert!(
        hint_text(&rt).contains("gallery list item opened"),
        "rendered footer shows the list host event: {:?}",
        hint_text(&rt)
    );
    // Select column: open the tier dropdown, pick Plus.
    let rows_key = rt
        .state
        .ui
        .controller
        .field_instances()
        .into_iter()
        .find(|i| i.component == "EditableTable" && i.name == "picks")
        .expect("gallery table instance")
        .draft_key;
    let trigger = format!("{rows_key}/r1/1/trigger");
    scroll_to(&mut rt, &trigger);
    tap(&mut rt, &trigger);
    let option = format!("{rows_key}/r1/1/option#1");
    scroll_to(&mut rt, &option);
    tap(&mut rt, &option);
    let v = rt.state.ui.controller.field_value(Some("gallery"), "picks");
    assert!(
        format!("{v:?}").contains("plus"),
        "select choice written back to state: {v:?}"
    );
    tap_scrolled(&mut rt, "Button@gallerySaveBtn");
    assert!(
        has_label(&rt, |n| n == "Gallery picks saved"),
        "save revealed its callout"
    );
    let last = rt
        .state
        .ui
        .submissions
        .last()
        .expect("gallery save submission");
    assert!(
        format!("{last}").contains("plus"),
        "submission summary carries the choice: {last}"
    );
}

/// The README "Gallery scene" list is generated from the program
/// source: this fails if the scene stops using a claimed
/// component (or gains an unclaimed one), and pins the required
/// gallery features in the program text.
#[test]
fn readme_gallery_section_matches_program() {
    let src = gallery_program::GALLERY_PROGRAM;
    let used = openui_rune::registry::components_used_in(src);
    for required in [
        "MarkDownRenderer",
        "EditableTable",
        "RadarChart",
        "PieChart",
        "ListItem",
        "Image",
        "ImageBlock",
        "Icon",
    ] {
        assert!(
            used.contains(&required),
            "gallery must exercise {required}: {used:?}"
        );
    }
    assert!(src.contains("https://burnthechat.com/guide"));
    assert!(src.contains("https://example.com/steal"));
    assert!(src.contains("\"donut\""), "donut pie variant present");
    assert!(src.contains("type: \"select\""), "select column present");
    let readme_path = format!("{}/../../README.md", env!("CARGO_MANIFEST_DIR"));
    let readme =
        std::fs::read_to_string(&readme_path).unwrap_or_else(|e| panic!("read {readme_path}: {e}"));
    let block = readme
        .split_once("<!-- gallery:generated:start -->")
        .and_then(|(_, rest)| {
            rest.split_once("<!-- gallery:generated:end -->")
                .map(|(b, _)| b)
        })
        .unwrap_or_else(|| panic!("README missing gallery markers"));
    assert_eq!(
        block.trim(),
        openui_rune::registry::gallery_markdown(src).trim(),
        "README gallery block is stale; regenerate with \
         `cargo run -q -p openui-rune --bin coverage -- --readme README.md`"
    );
    assert!(
        readme.contains("## Gallery scene"),
        "README has a Gallery scene section"
    );
    // The replay program embeds its media; the fixture-URL
    // variant exists only for the /gallery/sse route.
    assert!(
        src.contains("data:image/png;base64,"),
        "replay program embeds the PNG"
    );
    assert!(
        src.contains("data:image/svg+xml;base64,"),
        "replay embeds SVG"
    );
    let url_variant = gallery_program::gallery_fixture_url_program();
    assert!(
        url_variant.contains("http://127.0.0.1:18765/img.png"),
        "SSE variant carries the fixture photo URL"
    );
    assert!(
        !url_variant.contains("data:image"),
        "SSE variant has no embedded media left: {}",
        &url_variant[..url_variant.len().min(200)]
    );
}

/// Regression (M1 real-window check): pies rendered as ellipses
/// wider than tall. Both gallery pie plots (and their canvases)
/// must be square at wide and narrow pane widths.
#[test]
fn gallery_pie_plots_are_square_at_wide_and_narrow_widths() {
    fn bounds_with_suffix(
        node: &serde_json::Value,
        needle: &str,
        suffix: &str,
    ) -> Option<[f64; 4]> {
        if let Some(k) = node.get("key").and_then(|v| v.as_str())
            && k.contains(needle)
            && k.ends_with(suffix)
        {
            return node_bounds(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|c| bounds_with_suffix(c, needle, suffix))
    }
    for size in [(1240.0, 820.0), (700.0, 820.0)] {
        let rt = complete_runtime(DemoScene::Gallery, size);
        let tree = rt.accessibility_json();
        for stmt in ["plainPie", "donutPie"] {
            let plot = bounds_with_suffix(&tree, &format!("PieChart@{stmt}"), "/pie-plot")
                .unwrap_or_else(|| panic!("{stmt} pie-plot at {size:?}"));
            assert!(
                (plot[2] - plot[3]).abs() <= 1.0,
                "{stmt} pie-plot square at {size:?}: {plot:?}"
            );
            assert!(plot[2] > 50.0, "{stmt} pie-plot sized: {plot:?}");
            let canvas = bounds_with_suffix(&tree, &format!("PieChart@{stmt}"), "/canvas")
                .unwrap_or_else(|| panic!("{stmt} canvas at {size:?}"));
            assert!(
                (canvas[2] - canvas[3]).abs() <= 1.0,
                "{stmt} canvas square at {size:?}: {canvas:?}"
            );
        }
    }
}

#[test]
fn travel_album_is_offline_interactive_and_stable_across_edits() {
    use openui_rune::assets::AssetView;
    let mut st = init();
    scene_complete(&mut st);
    let mut rt = Runtime::new(
        st,
        view,
        (1240., 820.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.frame(0.);
    run_hands_off(&mut rt, 2000);
    for name in ["inari", "bamboo", "gold", "market", "lanterns"] {
        assert!(
            matches!(
                rt.state
                    .ui
                    .controller
                    .asset_view(&format!("asset:kyoto/{name}")),
                AssetView::Ready(_)
            ),
            "{name} failed to decode offline"
        );
    }
    assert!(has_label(&rt, |n| n.contains("Late afternoon")
        && !n.starts_with("Show ")));
    tap(&mut rt, "/pick#1");
    run_hands_off(&mut rt, 100);
    assert!(has_label(&rt, |n| n.contains("First light")
        && !n.starts_with("Show ")));
    tap(&mut rt, "/route#1/1");
    run_hands_off(&mut rt, 100);
    assert!(has_label(&rt, |n| n.contains("Iwatayama")));
    tap(&mut rt, "/pick#0");
    run_hands_off(&mut rt, 100);
    assert!(has_label(&rt, |n| n.contains("Kitsune udon")));
    tap(&mut rt, "/pick#1");
    run_hands_off(&mut rt, 100);
    rt.update(|st: &mut State, _: &mut Tx| {
        st.ui.controller.apply_edit(program::EDIT_PATCH);
        st.ui.sync_edits();
    });
    rt.frame(0.);
    run_hands_off(&mut rt, 100);
    assert!(has_label(&rt, |n| n.contains("Earlier start")));
    assert!(has_label(&rt, |n| n.contains("Iwatayama")));
    tap(&mut rt, "/route#1/0");
    run_hands_off(&mut rt, 100);
    assert!(has_label(&rt, |n| n.contains("Coffee beside the river")));
    assert!(has_label(&rt, |n| n.contains("First light")
        && !n.starts_with("Show ")));
}

#[test]
fn travel_registration_is_exact_and_survives_controller_restart() {
    use openui_rune::assets::AssetView;
    let mut c = Controller::new();
    let url = "asset:kyoto/inari";
    assert!(matches!(c.asset_view(url), AssetView::Blocked(_)));
    c.register_image(url, include_bytes!("../../../../assets/kyoto/inari.jpg"));
    c.restart();
    assert!(matches!(c.asset_view(url), AssetView::Loading));
    for unknown in [
        "asset:kyoto/inari.jpg",
        "asset:kyoto/../inari",
        "file:///tmp/inari.jpg",
    ] {
        assert!(matches!(c.asset_view(unknown), AssetView::Blocked(_)));
    }
}

/// Regression (M1 real-window check): with only the app running
/// (no fixture server), the gallery replay's embedded PNG and
/// SVG and both Context photos decode to real pixels offline.
#[test]
fn gallery_embedded_media_decodes_offline() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    // Drive by the app's own wakes until every asset settles.
    let _ = run_hands_off(&mut rt, 2000);
    let png = format!("data:image/png;base64,{}", gallery_program::PHOTO_B64);
    let svg = format!("data:image/svg+xml;base64,{}", gallery_program::VECTOR_B64);
    assert!(!gallery_program::GALLERY_PROGRAM.contains("http://127.0.0.1"));
    for (label, url) in [
        ("embedded PNG", png.as_str()),
        ("embedded SVG", svg.as_str()),
    ] {
        assert!(
            matches!(
                rt.state.ui.controller.asset_view(url),
                openui_rune::assets::AssetView::Ready(_)
            ),
            "{label} must decode offline"
        );
    }
    assert!(matches!(
        rt.state.ui.controller.asset_view("asset:kyoto/lanterns"),
        openui_rune::assets::AssetView::Ready(_)
    ));
    tap_scrolled(&mut rt, "SnippetCardItem@snippetItem");
    run_hands_off(&mut rt, 2000);
    assert!(has_label(&rt, |n| n.contains("Arashiyama at dawn")));
    assert!(matches!(
        rt.state.ui.controller.asset_view("asset:kyoto/bamboo"),
        openui_rune::assets::AssetView::Ready(_)
    ));
    assert!(
        !rt.state.ui.controller.assets_loading(),
        "all gallery assets settled"
    );
}

#[test]
fn streaming_image_waits_for_the_literal_not_the_whole_document() {
    use openui_rune::assets::AssetView;
    let mut c = Controller::new();
    c.push_chunk("root = ImageBlock(\"", false);
    let url = format!("data:image/svg+xml;base64,{}", gallery_program::VECTOR_B64);
    for (i, byte) in url.as_bytes().iter().enumerate() {
        c.push_chunk(&char::from(*byte).to_string(), false);
        assert!(
            matches!(c.asset_view(&url[..=i]), AssetView::Loading),
            "byte {i}"
        );
        assert!(!c.assets_loading(), "no worker for prefix {i}");
    }
    c.push_chunk("\", \"Sunset\")\n", false);
    assert!(c.assets_loading());
    assert!(c.is_streaming());

    // A real decode error is visible even before the next statement completes.
    let mut c = Controller::new();
    let bad = "data:image/svg+xml;base64,Zm9v";
    c.push_chunk(
        &format!("root = ImageBlock(\"{bad}\")\nother = Text(\""),
        false,
    );
    for _ in 0..200 {
        if c.pump_assets() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(c.asset_view(bad), AssetView::Failed(_)));
    assert!(matches!(
        c.asset_view("file:///private"),
        AssetView::Blocked(_)
    ));
}
